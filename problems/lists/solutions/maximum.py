def maximum(numbers):
    best = numbers[0]
    for x in numbers:
        if x > best:
            best = x
    return best
