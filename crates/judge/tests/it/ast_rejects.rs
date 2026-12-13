use super::*;

#[test]
fn ast_rejects() {
    let sandbox = sandbox();
    let problem = problem("f", vec![(vec![], int(1))]);
    let table = [
        ("def f():\n    exec('x = 1')\n    return 1\n", 2, "`exec`"),
        ("def f():\n    return eval('1')\n", 2, "`eval`"),
        (
            "def f():\n    return __import__('math').floor(1.5)\n",
            2,
            "`__import__`",
        ),
        (
            "def f():\n    return len(open('/etc/passwd').read())\n",
            2,
            "`open`",
        ),
        ("def f():\n    _x = 1\n    return _x\n", 2, "`_x`"),
        (
            "def f():\n    return f.__code__.co_argcount + 1\n",
            2,
            "`__code__`",
        ),
        ("import os\ndef f():\n    return 1\n", 1, "`os`"),
        ("from os import path\ndef f():\n    return 1\n", 1, "`os`"),
        (
            "import collections.abc\ndef f():\n    return len(collections.abc.sys.modules)\n",
            3,
            "`sys`",
        ),
        ("def f():\n    return getattr(1, 'real')\n", 2, "`getattr`"),
        ("import string\ndef f():\n    return 1\n", 1, "`string`"),
        (
            "import functools\nseen = {}\nHolder = type('Holder', (), {'__globals__': seen})\ndef f():\n    return 1\n",
            3,
            "'__globals__'",
        ),
        ("def f():\n    return 1 if 'x' else f'__{1}'\n", 2, "'__'"),
    ];
    std::thread::scope(|scope| {
        for (code, line, construct) in table {
            let (sandbox, problem) = (&sandbox, &problem);
            scope.spawn(move || {
                let verdict = submit(sandbox, code, problem);
                let Verdict::CompileError {
                    line: found,
                    message,
                } = &verdict
                else {
                    panic!("{code:?} gave {verdict:?}");
                };
                assert_eq!(*found, Some(line), "{code:?}: {message}");
                assert!(message.contains(construct), "{code:?}: {message}");
            });
        }
    });
}

#[test]
fn allowed_imports_and_underscore_loop_variable_pass() {
    let problem = problem("f", vec![(vec![int(3)], int(6))]);
    let code = "import math\nfrom functools import reduce\nimport collections\n\ndef f(n):\n    total = 0\n    for _ in range(n):\n        total += 2\n    return math.floor(reduce(lambda a, b: a + b, [total], 0))\n";
    let verdict = submit(&sandbox(), code, &problem);
    assert!(matches!(verdict, Verdict::Accepted { .. }), "{verdict:?}");
}

#[test]
fn guarded_import_holds_past_the_ast_check() {
    let problem = problem("f", vec![(vec![], text("ok"))]);
    let code = "import functools\nseen = {}\ndunder = \"_\" * 2\nHolder = type(\"Holder\", (), {dunder + \"globals__\": seen})\ndef f():\n    functools.update_wrapper(Holder(), f, assigned=(), updated=(dunder + \"globals__\",))\n    return seen[dunder + \"builtins__\"][dunder + \"import__\"](\"os\").name\n";
    let verdict = submit(&sandbox(), code, &problem);
    let Verdict::RuntimeError {
        test: Some(0),
        kind,
        message,
    } = &verdict
    else {
        panic!("the guarded import was reached and passed: {verdict:?}");
    };
    assert_eq!(kind, "ImportError", "{message}");
    assert!(message.contains("'os'"), "{message}");
}
