local r = {}
for i = 1, 300000 do local v = (i * 7919) % 10007; if v > 5000 then r[#r + 1] = {n = i, v = v} end end
table.sort(r, function(a, b) if a.v ~= b.v then return a.v < b.v end return a.n < b.n end)
print(r[1].n, r[1].v)
