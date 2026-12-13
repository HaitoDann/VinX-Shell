// Extension VXS : commandes d'exécution et diagnostics de `vxs check`.
// Aucune dépendance : seulement l'API de VS Code et Node.
const vscode = require('vscode');
const { execFile } = require('child_process');

function exe() {
  return vscode.workspace.getConfiguration('vxs').get('path') || 'vxs';
}

function runInTerminal(doc, dry) {
  const go = () => {
    const t = vscode.window.terminals.find((x) => x.name === 'VXS') || vscode.window.createTerminal('VXS');
    t.show();
    const q = (s) => (process.platform === 'win32' ? `& "${s}"` : `'${s.replace(/'/g, "'\\''")}'`);
    const file = process.platform === 'win32' ? `"${doc.fileName}"` : q(doc.fileName);
    t.sendText(`${process.platform === 'win32' ? q(exe()) : q(exe())} ${dry ? '--dry-run ' : ''}${file}`);
  };
  doc.isDirty ? doc.save().then(go) : go();
}

const suggestions = new Map();

// Sortie de `vxs check --json` : [{severity, message, line, col, end_line, end_col}], plus `needs`.
function check(doc, coll) {
  if (doc.languageId !== 'vxs' || doc.uri.scheme !== 'file') return;
  execFile(exe(), ['check', '--json', doc.fileName], { timeout: 10000 }, (err, stdout) => {
    let report;
    try { report = JSON.parse(stdout); } catch (_) {
      if (err && err.code === 'ENOENT') vscode.window.showWarningMessage(`VXS : exécutable introuvable (${exe()}). Réglez « vxs.path ».`);
      return;
    }
    const sev = { error: 0, warning: 1, info: 2 };
    const diags = report.diagnostics.map((d) => {
      const r = new vscode.Range(d.line - 1, d.col - 1, d.end_line - 1, Math.max(d.end_col - 1, d.col));
      const x = new vscode.Diagnostic(r, d.message, sev[d.severity] ?? 1);
      x.source = 'vxs check';
      return x;
    });
    if (report.suggested_needs) {
      const x = new vscode.Diagnostic(new vscode.Range(0, 0, 0, 0), `permissions proposées :\n${report.suggested_needs}`, vscode.DiagnosticSeverity.Hint);
      x.source = 'vxs check';
      x.code = 'needs';
      suggestions.set(doc.uri.toString(), report.suggested_needs);
      diags.push(x);
    }
    coll.set(doc.uri, diags);
  });
}

class NeedsFix {
  provideCodeActions(doc, _range, ctx) {
    return ctx.diagnostics.filter((d) => d.code === 'needs').map((d) => {
      const block = suggestions.get(doc.uri.toString()) || '';
      const a = new vscode.CodeAction('Insérer le bloc needs proposé', vscode.CodeActionKind.QuickFix);
      a.edit = new vscode.WorkspaceEdit();
      let i = 0;
      while (i < doc.lineCount && (/^\s*(#.*)?$/.test(doc.lineAt(i).text))) i++;
      const first = i < doc.lineCount ? doc.lineAt(i).text : '';
      let end = -1;
      if (/^\s*needs(:|\s+all\b)/.test(first) || (/^\s*needs\s*\{/.test(first) && first.includes('}'))) end = i;
      else if (/^\s*needs\s*\{/.test(first)) {
        for (let k = i; k < doc.lineCount; k++) if (doc.lineAt(k).text.includes('}')) { end = k; break; }
      }
      if (end >= 0) a.edit.replace(doc.uri, new vscode.Range(i, 0, end, doc.lineAt(end).text.length), block);
      else a.edit.insert(doc.uri, new vscode.Position(i, 0), block + '\n\n');
      a.diagnostics = [d];
      return a;
    });
  }
}

function activate(context) {
  const coll = vscode.languages.createDiagnosticCollection('vxs');
  const onSave = (doc) => vscode.workspace.getConfiguration('vxs').get('checkOnSave') && check(doc, coll);
  context.subscriptions.push(
    coll,
    vscode.commands.registerCommand('vxs.run', () => vscode.window.activeTextEditor && runInTerminal(vscode.window.activeTextEditor.document, false)),
    vscode.commands.registerCommand('vxs.dryRun', () => vscode.window.activeTextEditor && runInTerminal(vscode.window.activeTextEditor.document, true)),
    vscode.commands.registerCommand('vxs.check', () => vscode.window.activeTextEditor && check(vscode.window.activeTextEditor.document, coll)),
    vscode.workspace.onDidSaveTextDocument(onSave),
    vscode.workspace.onDidOpenTextDocument(onSave),
    vscode.workspace.onDidCloseTextDocument((d) => coll.delete(d.uri)),
    vscode.languages.registerCodeActionsProvider('vxs', new NeedsFix(), { providedCodeActionKinds: [vscode.CodeActionKind.QuickFix] }),
  );
  vscode.workspace.textDocuments.forEach(onSave);
}

module.exports = { activate, deactivate() {} };
