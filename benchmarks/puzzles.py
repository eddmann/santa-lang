"""Public sample seeds, scalable part-two kernels and independent answer checks."""


def recipes(n):
    # Read a ten-digit window in the generated scoreboard. An integer answer
    # makes a leading zero harmless in the CLI protocol.
    scores = bytearray([3, 7])
    a, b = 0, 1
    while len(scores) < n:
        total = scores[a] + scores[b]
        scores.extend(map(int, str(total)))
        a = (a + scores[a] + 1) % len(scores)
        b = (b + scores[b] + 1) % len(scores)
    return int("".join(map(str, scores[n - 10 : n])))


def memory_game(n):
    # A dictionary provides an independent check on dense nil-filled storage.
    last = {0: 1, 3: 2}
    number = 6
    for turn in range(3, n):
        old = last.get(number, turn)
        last[number] = turn
        number = turn - old
    return number


def cups(n):
    labels = [3, 8, 9, 1, 2, 5, 4, 6, 7]
    total = max(9, n // 10)
    labels.extend(range(10, total + 1))
    links = dict(zip(labels, labels[1:] + labels[:1]))
    current = labels[0]
    for _ in range(n):
        a = links[current]
        b = links[a]
        c = links[b]
        dest = current - 1 or total
        while dest in (a, b, c):
            dest = dest - 1 or total
        links[current], links[c], links[dest] = links[c], links[dest], a
        current = links[current]
    return links[1] * links[links[1]]


def sonar(n):
    depths = [(i * 7) % 101 for i in range(n)]
    sums = [sum(depths[i:i + 3]) for i in range(n - 2)]
    return sum(b > a for a, b in zip(sums, sums[1:]))
