local t = 0
for i = 1, 3000000 do t = t + (i * i) % 7 end
print(t)
