# The Typologym problems

The coding problems in this directory are grouped into code domains, one directory per domain.
A player solves a problem by writing one Python function, and the judge runs it against the tests of the problem.

## A domain

A domain is a directory `problems/<domain>/`, and its name is the id of the domain.
An id has at most 32 characters, and each character is a lowercase ASCII letter, a digit, or `-`.
The directory holds `domain.toml`, one `<problem>.toml` per problem, and a reference solution `solutions/<problem>.py` for each problem.
The achievements of a domain, such as solving every problem or every problem of difficulty 1, follow from its problems, so a new domain needs no code.

`domain.toml` names the domain and its license:

    id = "math"
    name.de = "Mathematik"
    name.en = "Math"
    description.de = "Kleine Rechenaufgaben: Flächen, Folgen, Teiler und Primzahlen."
    description.en = "Small arithmetic tasks: areas, sequences, divisors, and primes."
    license = "MIT OR Apache-2.0"
    license_url = "https://opensource.org/licenses/MIT"

## A problem

A problem file is named after the id of the problem, which follows the same rules as the id of a domain.
It holds these fields, and no others:

    id                    the id of the problem, the same as the file name without `.toml`
    domain                the id of the domain, the same as the directory name
    title.de, title.en    the title in German and in English
    task.de, task.en      the task in German and in English, with `code` in backticks
    difficulty            1, 2, or 3
    function              the name of the function the player writes
    params                the names of its parameters, in order
    starter               the code the editor starts with, which opens with `def <function>(<params>):`
    target_instructions   the number of executed bytecode instructions that counts as efficient
    [[tests]]             one table per test, three to six of them

Each test holds these fields:

    args        the arguments of one call, as an array with one entry per parameter
    expected    the value the call returns
    tolerance   optional, for a float: the result passes when it differs from `expected` by at most `tolerance` times the larger of 1 and the size of `expected`
    edge        optional, `true` for an edge case such as 0, a negative number, an empty input, or an umlaut

A value is a boolean, an integer, a float, a string, or an array of values, and Python sees an array as a list.
A float without a tolerance must match exactly.
Every problem has at least one edge case.
The tests cover the cases a player is likely to get wrong, and they do not try to be exhaustive.

An example, with two of its five tests:

    id = "gcd"
    domain = "math"
    title.de = "Größter gemeinsamer Teiler"
    title.en = "Greatest common divisor"
    task.de = "Gib den größten gemeinsamen Teiler von `a` und `b` zurück, ohne `math.gcd`. ..."
    task.en = "Return the greatest common divisor of `a` and `b`, without `math.gcd`. ..."
    difficulty = 2
    function = "gcd"
    params = ["a", "b"]
    starter = '''
    def gcd(a, b):
        pass
    '''
    target_instructions = 250

    [[tests]]
    args = [12, 18]
    expected = 6

    [[tests]]
    args = [0, 0]
    expected = 0
    edge = true

## What a solution can use

A solution can import `math`, `string`, `collections`, `itertools`, `functools`, `heapq`, and `bisect`, and no other module.
It cannot use `exec`, `eval`, `compile`, `__import__`, `open`, `globals`, `locals`, `vars`, `getattr`, `setattr`, or any name that starts with `_`.
The judge runs it under CPython 3.13 in a sandbox that denies every operation on the system, such as files, processes, and the network.
A task therefore never needs more than the arguments and these modules.

## The reference solution

`solutions/<problem>.py` holds a solution that passes every test of the problem within `target_instructions`.
So `target_instructions` is at least the count the judge reports for the reference solution.
The tests of the `coding` and `judge` crates check that the fields of each problem fit together, and run each reference solution through the judge:

    cargo nextest run -p coding -p judge

The judge tests run the CPython 3.13 that the environment variable `TYPOLOGYM_PYTHON` names, or the one that `uv python find 3.13` finds.
