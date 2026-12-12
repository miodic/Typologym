use super::*;

#[test]
fn deterministic_count() {
    let sandbox = sandbox();
    let problem = problem("f", vec![(vec![int(10)], int(4)), (vec![int(0)], int(4))]);
    let code = "def f(n):\n    seen = 0\n    for w in {'apple', 'pear', 'fig', 'kiwi', 'plum', 'lime', 'date'}:\n        seen += 1\n        if w < 'k':\n            break\n    a, b = 0, 1\n    for _ in range(n):\n        a, b = b, a + b\n    return 4\n";
    let counts: Vec<u64> = (0..3)
        .map(|_| match submit(&sandbox, code, &problem) {
            Verdict::Accepted { instructions } => instructions,
            verdict => panic!("{verdict:?}"),
        })
        .collect();
    assert!(counts[0] > 0, "{counts:?}");
    assert!(counts.iter().all(|&count| count == counts[0]), "{counts:?}");
}

#[test]
fn count_covers_the_submitted_code_only() {
    let sandbox = sandbox();
    let problem = problem("f", vec![(vec![], int(1))]);
    let short = "def f():\n    return 1\n";
    let with_library =
        "import math\ndef f():\n    return math.floor(sum(sorted(range(1000))) / 499500)\n";
    let count = |code: &str| match submit(&sandbox, code, &problem) {
        Verdict::Accepted { instructions } => instructions,
        verdict => panic!("{verdict:?}"),
    };
    let short = count(short);
    let with_library = count(with_library);
    assert!(short > 0 && short < 10, "{short}");
    assert!(with_library < 30, "{with_library}");
}

#[test]
fn module_level_work_counts() {
    let sandbox = sandbox();
    let problem = problem("f", vec![(vec![], int(1))]);
    let count = |code: &str| match submit(&sandbox, code, &problem) {
        Verdict::Accepted { instructions } => instructions,
        verdict => panic!("{verdict:?}"),
    };
    let plain = count("def f():\n    return 1\n");
    let table =
        count("table = []\nfor i in range(1000):\n    table.append(i)\ndef f():\n    return 1\n");
    assert!(table > plain + 1000, "plain {plain} table {table}");
}
