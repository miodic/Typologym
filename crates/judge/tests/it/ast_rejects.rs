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
fn import_guard_holds_behind_an_ast_bypass() {
    let problem = problem("f", vec![(vec![], int(1))]);
    let code = "import string\ndef f():\n    env = string.Formatter().get_field('0.__globals__', (f,), {})[0]\n    env['__builtins__']['__import__']('json')\n    return 1\n";
    let verdict = submit(&sandbox(), code, &problem);
    assert!(
        matches!(&verdict, Verdict::RuntimeError { test: Some(0), kind, message } if kind == "ImportError" && message.contains("not allowed")),
        "{verdict:?}"
    );
}
