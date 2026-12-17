r = [{"n": i, "v": (i * 7919) % 10007} for i in range(1, 300001)]
r = sorted([x for x in r if x["v"] > 5000], key=lambda x: x["v"])
print(r[0])
