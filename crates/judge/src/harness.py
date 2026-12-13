import ast
import builtins
import ctypes
import json
import math
import sys

ALLOWED = ("math", "collections", "itertools", "functools", "heapq", "bisect")
PRELOAD = ALLOWED + ("collections.abc",)
FORBIDDEN = frozenset(
    (
        "exec",
        "eval",
        "compile",
        "__import__",
        "open",
        "globals",
        "locals",
        "vars",
        "getattr",
        "setattr",
        "delattr",
        "breakpoint",
        "input",
        "help",
        "sys",
    )
)
SOURCE_NAME = "<solution>"
TOOL_ID = 3
MESSAGE_CAP = 500
REPR_CAP = 200
DEPTH_CAP = 50
INT_MIN = -(2**63)
INT_MAX = 2**63 - 1


class Sink:
    def write(self, text):
        return len(text)

    def flush(self):
        pass


def install_stage2(hexprog):
    prog = bytes.fromhex(hexprog)

    class SockFprog(ctypes.Structure):
        _fields_ = [("len", ctypes.c_ushort), ("filter", ctypes.c_void_p)]

    buf = ctypes.create_string_buffer(prog, len(prog))
    fprog = SockFprog(len(prog) // 8, ctypes.cast(buf, ctypes.c_void_p))
    libc = ctypes.CDLL(None, use_errno=True)
    pr_set_seccomp = 22
    seccomp_mode_filter = 2
    if libc.prctl(pr_set_seccomp, seccomp_mode_filter, ctypes.byref(fprog), 0, 0) != 0:
        raise OSError(ctypes.get_errno(), "installing the stage 2 seccomp filter failed")


def names(node):
    if isinstance(node, ast.Name):
        yield node.id
    elif isinstance(node, ast.Attribute):
        yield node.attr
    elif isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
        yield node.name
    elif isinstance(node, ast.arg):
        yield node.arg
    elif isinstance(node, ast.keyword):
        if node.arg:
            yield node.arg
    elif isinstance(node, ast.alias):
        yield from node.name.split(".")
        if node.asname:
            yield node.asname
    elif isinstance(node, ast.ImportFrom):
        if node.module:
            yield from node.module.split(".")
    elif isinstance(node, (ast.Global, ast.Nonlocal)):
        yield from node.names
    elif isinstance(node, ast.ExceptHandler):
        if node.name:
            yield node.name
    elif isinstance(node, (ast.MatchAs, ast.MatchStar)):
        if node.name:
            yield node.name
    elif isinstance(node, ast.MatchMapping):
        if node.rest:
            yield node.rest
    elif isinstance(node, ast.MatchClass):
        yield from node.kwd_attrs
    elif isinstance(node, (ast.TypeVar, ast.ParamSpec, ast.TypeVarTuple)):
        yield node.name


def rejected(tree):
    for node in ast.walk(tree):
        line = getattr(node, "lineno", 0)
        for name in names(node):
            if name in FORBIDDEN:
                return line, "`%s` is not allowed" % name
            if name.startswith("_") and name != "_":
                return line, "the name `%s` starts with an underscore, which is not allowed" % name
        if isinstance(node, ast.Constant) and isinstance(node.value, str) and node.value.startswith("__"):
            return line, "the string %r starts with two underscores, which is not allowed" % node.value
        if isinstance(node, ast.ImportFrom):
            if node.level:
                return line, "a relative import is not allowed"
            if node.module.partition(".")[0] not in ALLOWED:
                return line, "the import of `%s` is not allowed" % node.module
        if isinstance(node, ast.Import):
            for alias in node.names:
                if alias.name.partition(".")[0] not in ALLOWED:
                    return line, "the import of `%s` is not allowed" % alias.name
    return None


def player_builtins():
    real_import = builtins.__import__

    def guarded_import(name, globals=None, locals=None, fromlist=(), level=0):
        if level != 0 or name.partition(".")[0] not in ALLOWED:
            raise ImportError("the import of %r is not allowed" % name)
        return real_import(name, globals, locals, fromlist, level)

    table = dict(vars(builtins))
    for name in FORBIDDEN:
        table.pop(name, None)
    table["__import__"] = guarded_import
    return table


def solution_codes(code):
    stack = [code]
    while stack:
        c = stack.pop()
        yield c
        for k in c.co_consts:
            if isinstance(k, type(code)):
                stack.append(k)


def capped_repr(v):
    try:
        return repr(v)[:REPR_CAP]
    except Exception:
        return "<%s>" % type(v).__name__


def to_json(v, depth=0):
    if depth > DEPTH_CAP:
        return capped_repr(v)
    if v is None or isinstance(v, bool):
        return v
    if isinstance(v, int):
        return v if INT_MIN <= v <= INT_MAX else capped_repr(v)
    if isinstance(v, float):
        return v if math.isfinite(v) else capped_repr(v)
    if isinstance(v, str):
        try:
            v.encode("utf-8")
            return v
        except UnicodeEncodeError:
            return capped_repr(v)
    if isinstance(v, (list, tuple)):
        return [to_json(x, depth + 1) for x in v]
    return capped_repr(v)


def text(e):
    try:
        return str(e)[:MESSAGE_CAP]
    except Exception:
        return ""


def main():
    out = sys.stdout

    def emit(obj):
        sys.stdout = sys.stderr = out
        out.write(json.dumps(obj))
        out.flush()

    req = json.loads(sys.stdin.buffer.read())
    for name in PRELOAD:
        __import__(name)
    install_stage2(req["seccomp2"])
    checks = {"on": True, "off": False}[req["checks"]]

    try:
        tree = ast.parse(req["code"], SOURCE_NAME)
        found = rejected(tree) if checks else None
        if found:
            emit({"status": "compile_error", "line": found[0], "message": found[1]})
            return
        code = compile(tree, SOURCE_NAME, "exec", dont_inherit=True)
    except SyntaxError as e:
        emit({"status": "compile_error", "line": e.lineno, "message": e.msg})
        return
    except (ValueError, MemoryError, RecursionError) as e:
        emit({"status": "compile_error", "line": None, "message": text(e)})
        return

    counter = [0]
    mon = sys.monitoring
    mon.use_tool_id(TOOL_ID, "judge")

    def on_instruction(_code, _offset):
        counter[0] += 1

    mon.register_callback(TOOL_ID, mon.events.INSTRUCTION, on_instruction)
    for c in solution_codes(code):
        mon.set_local_events(TOOL_ID, c, mon.events.INSTRUCTION)

    env = {"__name__": "solution", "__builtins__": player_builtins() if checks else builtins}
    sys.stdout = sys.stderr = Sink()
    try:
        exec(code, env)
    except MemoryError:
        emit({"status": "memory_limit"})
        return
    except BaseException as e:
        emit({"status": "runtime_error", "kind": type(e).__name__, "message": text(e)})
        return

    function = req["function"]
    fn = env.get(function)
    if not callable(fn):
        emit({"status": "compile_error", "line": None, "message": "the function `%s` is not defined" % function})
        return

    outcomes = []
    try:
        for args in req["tests"]:
            try:
                got = fn(*args)
            except MemoryError:
                raise
            except BaseException as e:
                outcomes.append({"raised": {"kind": type(e).__name__, "message": text(e)}})
                continue
            try:
                returned = to_json(got)
            except MemoryError:
                raise
            except BaseException as e:
                outcomes.append({"raised": {"kind": type(e).__name__, "message": text(e)}})
                continue
            outcomes.append({"returned": returned})
    except MemoryError:
        emit({"status": "memory_limit"})
        return
    instructions = counter[0]
    emit({"status": "ok", "outcomes": outcomes, "instructions": instructions})


main()
