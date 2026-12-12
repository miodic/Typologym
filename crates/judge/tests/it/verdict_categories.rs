use super::*;

fn one_test(code: &str) -> Verdict {
    submit(&sandbox(), code, &problem("f", vec![(vec![], int(1))]))
}

#[test]
fn compile_error_names_the_line() {
    let verdict = one_test("def f():\n    return 1\nx = = 2\n");
    assert!(
        matches!(verdict, Verdict::CompileError { line: Some(3), .. }),
        "{verdict:?}"
    );
    let verdict = one_test("def f(:\n    pass\n");
    assert!(
        matches!(verdict, Verdict::CompileError { line: Some(1), .. }),
        "{verdict:?}"
    );
}

#[test]
fn missing_function_is_a_compile_error() {
    let verdict = one_test("def g():\n    return 1\n");
    let Verdict::CompileError {
        line: None,
        message,
    } = verdict
    else {
        panic!("{verdict:?}");
    };
    assert!(message.contains("`f`"), "{message}");
}

#[test]
fn runtime_error_names_the_test_and_kind() {
    let problem = problem("f", vec![(vec![int(1)], int(1)), (vec![int(0)], int(0))]);
    let verdict = submit(&sandbox(), "def f(x):\n    return 1 // x\n", &problem);
    assert!(
        matches!(&verdict, Verdict::RuntimeError { test: Some(1), kind, .. } if kind == "ZeroDivisionError"),
        "{verdict:?}"
    );
}

#[test]
fn module_level_error_has_no_test() {
    let verdict = one_test("x = [][0]\ndef f():\n    return 1\n");
    assert!(
        matches!(&verdict, Verdict::RuntimeError { test: None, kind, .. } if kind == "IndexError"),
        "{verdict:?}"
    );
}

#[test]
fn wrong_answer_names_the_test_and_value() {
    let problem = problem(
        "f",
        vec![
            (vec![int(1)], int(2)),
            (vec![int(2)], int(4)),
            (vec![int(3)], int(4)),
        ],
    );
    let verdict = submit(&sandbox(), "def f(x):\n    return x + 1\n", &problem);
    assert_eq!(
        verdict,
        Verdict::WrongAnswer {
            test: 1,
            got: int(3)
        }
    );
}

#[test]
fn umlauts_round_trip() {
    let problem = problem("f", vec![(vec![text("Grüße")], text("eßürG"))]);
    let verdict = submit(&sandbox(), "def f(s):\n    return s[::-1]\n", &problem);
    assert!(matches!(verdict, Verdict::Accepted { .. }), "{verdict:?}");
}

#[test]
fn unrepresentable_values_come_back_as_text() {
    let problem = problem("f", vec![(vec![], int(0))]);
    let verdict = submit(&sandbox(), "def f():\n    return 2 ** 70\n", &problem);
    assert_eq!(
        verdict,
        Verdict::WrongAnswer {
            test: 0,
            got: text("1180591620717411303424")
        }
    );
}

#[test]
fn infinite_loop_is_a_time_limit() {
    let verdict = one_test("def f():\n    while True:\n        pass\n");
    assert_eq!(verdict, Verdict::TimeLimit);
}

#[test]
fn one_gigabyte_is_a_memory_limit() {
    let verdict = one_test("def f():\n    return len(bytearray(1 << 30))\n");
    assert_eq!(verdict, Verdict::MemoryLimit);
}

#[test]
fn stack_overflow_is_a_crash() {
    let verdict = one_test(
        "def f():\n    it = iter([1])\n    for i in range(1000000):\n        it = map(abs, it)\n    return next(it)\n",
    );
    assert!(
        matches!(&verdict, Verdict::RuntimeError { test: None, kind, .. } if kind == "crash"),
        "{verdict:?}"
    );
}

#[test]
fn deep_recursion_is_a_recursion_error() {
    let verdict = one_test("def f():\n    return f() + 1\n");
    assert!(
        matches!(&verdict, Verdict::RuntimeError { test: Some(0), kind, .. } if kind == "RecursionError"),
        "{verdict:?}"
    );
}

#[test]
fn null_byte_is_a_compile_error() {
    let verdict = one_test("def f():\n    return 1\0\n");
    assert!(
        matches!(verdict, Verdict::CompileError { .. }),
        "{verdict:?}"
    );
}

#[test]
fn odd_returned_object_is_a_raised_outcome() {
    let table = [
        (
            sandbox(),
            "class S(str):\n    def encode(self, *args):\n        raise ValueError('odd')\ndef f():\n    return S('x')\n",
            "ValueError",
        ),
        (
            sandbox(),
            "class S(str):\n    def encode(self, *args):\n        raise SystemExit\ndef f():\n    return S('x')\n",
            "SystemExit",
        ),
        (
            sandbox().without_python_checks(),
            "class L(list):\n    def __iter__(self):\n        raise TypeError('odd')\ndef f():\n    return L([1])\n",
            "TypeError",
        ),
    ];
    let problem = problem("f", vec![(vec![], int(1))]);
    for (sandbox, code, expected) in table {
        let verdict = submit(&sandbox, code, &problem);
        assert!(
            matches!(&verdict, Verdict::RuntimeError { test: Some(0), kind, .. } if kind == expected),
            "{code:?} gave {verdict:?}"
        );
    }
}
