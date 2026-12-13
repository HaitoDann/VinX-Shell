#![allow(dead_code)]
use std::cell::RefCell;
use std::io::Write;
use std::path::Path;
use std::rc::Rc;
use vxs::permissions::Policy;
use vxs::{Interpreter, Mode, VxsError};

#[derive(Clone, Default)]
pub struct Buf(pub Rc<RefCell<Vec<u8>>>);
impl Write for Buf {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Exécute `src` ; `setup` permet de régler l'interpréteur (cwd, audit…).
pub fn exec(
    src: &str,
    mode: Mode,
    setup: impl FnOnce(&mut Interpreter),
) -> Result<String, VxsError> {
    let buf = Buf::default();
    let mut it = Interpreter::new(Policy::unrestricted());
    it.out = Box::new(buf.clone());
    it.capture_external = true;
    setup(&mut it);
    it.run_source(src, mode)?;
    let out = String::from_utf8(buf.0.borrow().clone()).unwrap();
    Ok(out)
}

pub fn run(src: &str) -> String {
    exec(src, Mode::Interactive, |_| {}).unwrap_or_else(|e| panic!("{}", e.render(src, "test")))
}

pub fn run_at(src: &str, dir: &Path) -> Result<String, VxsError> {
    exec(src, Mode::Interactive, |it| it.cwd = dir.to_path_buf())
}

pub fn script_at(src: &str, dir: &Path) -> Result<String, VxsError> {
    exec(src, Mode::Script, |it| it.cwd = dir.to_path_buf())
}

pub fn fail(src: &str) -> VxsError {
    exec(src, Mode::Interactive, |_| {}).expect_err(src)
}
