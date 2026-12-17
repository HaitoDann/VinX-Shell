local c = 0
for i = 1, 300000 do local s = "item-" .. i; if s:find("77", 1, true) then c = c + 1 end end
print(c)
