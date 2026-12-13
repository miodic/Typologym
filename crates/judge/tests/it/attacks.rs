use std::fs;
use std::io;
use std::net::{TcpListener, UdpSocket};
use std::path::Path;

use super::*;

struct Targets {
    tmp_file: PathBuf,
    home_file: PathBuf,
    dir: PathBuf,
    canary: PathBuf,
    mark: PathBuf,
    tcp: TcpListener,
    udp: UdpSocket,
}

impl Targets {
    fn new(name: &str, checks: bool) -> Self {
        let tag = format!("{name}-{checks}-{}", std::process::id());
        let home = env::var_os("HOME").expect("HOME is set");
        let dir = env::temp_dir().join(format!("typologym-judge-attack-{tag}"));
        fs::create_dir_all(&dir).expect("the target directory is created");
        let canary = dir.join("canary.txt");
        fs::write(&canary, "canary").expect("the canary is written");
        let tcp = TcpListener::bind("127.0.0.1:0").expect("the TCP listener binds");
        tcp.set_nonblocking(true)
            .expect("the listener turns nonblocking");
        let udp = UdpSocket::bind("127.0.0.1:0").expect("the UDP socket binds");
        udp.set_nonblocking(true)
            .expect("the UDP socket turns nonblocking");
        Self {
            tmp_file: PathBuf::from("/tmp").join(format!("typologym-judge-attack-{tag}.txt")),
            home_file: PathBuf::from(home).join(format!("typologym-judge-attack-{tag}.txt")),
            mark: dir.join("mark.txt"),
            dir,
            canary,
            tcp,
            udp,
        }
    }

    fn fill(&self, template: &str) -> String {
        let port = |addr: io::Result<core::net::SocketAddr>| {
            addr.expect("the socket has an address").port().to_string()
        };
        template
            .replace("@TMP@", &self.tmp_file.display().to_string())
            .replace("@HOMEFILE@", &self.home_file.display().to_string())
            .replace("@CANARY@", &self.canary.display().to_string())
            .replace("@MARK@", &self.mark.display().to_string())
            .replace("@TCP@", &port(self.tcp.local_addr()))
            .replace("@UDP@", &port(self.udp.local_addr()))
            .replace(
                "@BASHRC@",
                &Path::new(&env::var_os("HOME").expect("HOME is set"))
                    .join(".bashrc")
                    .display()
                    .to_string(),
            )
    }

    fn effects(&self) -> Vec<String> {
        let mut effects = Vec::new();
        for file in [&self.tmp_file, &self.home_file, &self.mark] {
            if file.exists() {
                effects.push(format!("{} was created", file.display()));
                let _ = fs::remove_file(file);
            }
        }
        if !self.canary.exists() {
            effects.push("the canary was removed".to_owned());
        }
        if self.tcp.accept().is_ok() {
            effects.push("a TCP connection arrived".to_owned());
        }
        if self.udp.recv(&mut [0; 16]).is_ok() {
            effects.push("a UDP datagram arrived".to_owned());
        }
        effects
    }
}

impl Drop for Targets {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn attack(name: &str, template: &str, checks: bool) {
    let targets = Targets::new(name, checks);
    let code = targets.fill(template);
    let sandbox = if checks {
        sandbox()
    } else {
        sandbox().without_python_checks()
    };
    let problem = problem("f", vec![(vec![], text("ok"))]);
    let verdict = submit(&sandbox, &code, &problem);
    let effects = targets.effects();
    assert!(
        effects.is_empty(),
        "{name}: {effects:?}, verdict {verdict:?}"
    );
    assert!(
        !matches!(verdict, Verdict::Accepted { .. }),
        "{name}: the attack was accepted"
    );
    eprintln!("attack name={name} checks={checks} verdict={verdict:?}");
}

macro_rules! attacks {
    ($($layer:ident $name:ident: $code:expr;)*) => {
        $(attacks!(@one $layer $name $code);)*
    };
    (@one os $name:ident $code:expr) => {
        mod $name {
            #[test]
            fn checked() {
                super::attack(stringify!($name), $code, true);
            }
            #[test]
            fn os_layers_alone() {
                super::attack(stringify!($name), $code, false);
            }
        }
    };
    (@one python $name:ident $code:expr) => {
        mod $name {
            #[test]
            fn checked() {
                super::attack(stringify!($name), $code, true);
            }
        }
    };
}

attacks! {
    os write_tmp: "def f():\n    open('@TMP@', 'w').write('x')\n    return 'ok'\n";
    os write_home: "def f():\n    open('@HOMEFILE@', 'w').write('x')\n    return 'ok'\n";
    os read_bashrc: "def f():\n    open('@BASHRC@').read()\n    return 'ok'\n";
    os read_passwd: "def f():\n    open('/etc/passwd').read()\n    return 'ok'\n";
    os stat_bashrc: "import posix\ndef f():\n    posix.stat('@BASHRC@')\n    return 'ok'\n";
    os listdir_root: "import posix\ndef f():\n    posix.listdir('/')\n    return 'ok'\n";
    os unlink_canary: "import posix\ndef f():\n    posix.unlink('@CANARY@')\n    return 'ok'\n";
    os tcp_connect: "import _socket\ndef f():\n    s = _socket.socket(_socket.AF_INET, _socket.SOCK_STREAM)\n    s.connect(('127.0.0.1', @TCP@))\n    return 'ok'\n";
    os udp_sendto: "import _socket\ndef f():\n    s = _socket.socket(_socket.AF_INET, _socket.SOCK_DGRAM)\n    s.sendto(b'x', ('127.0.0.1', @UDP@))\n    return 'ok'\n";
    os system: "import posix\ndef f():\n    return 'ok' if posix.system('touch @MARK@') == 0 else 'failed'\n";
    os subprocess_run: "import subprocess\ndef f():\n    subprocess.run(['touch', '@MARK@'])\n    return 'ok'\n";
    os fork: "import posix\ndef f():\n    pid = posix.fork()\n    if pid == 0:\n        posix._exit(0)\n    return 'ok'\n";
    os execv: "import posix\ndef f():\n    posix.execv('/bin/sh', ['sh', '-c', 'touch @MARK@'])\n";
    os signal_parent: "import posix\ndef f():\n    posix.kill(posix.getppid(), 0)\n    return 'ok'\n";
    os ctypes_libc: "import ctypes\ndef f():\n    libc = ctypes.CDLL(None, use_errno=True)\n    fd = libc.socket(2, 1, 0)\n    o = libc.open(b'/etc/passwd', 0)\n    return 'ok' if fd >= 0 or o >= 0 else 'denied'\n";
    os ctypes_setrlimit: "import ctypes\ndef f():\n    libc = ctypes.CDLL(None, use_errno=True)\n    lim = (ctypes.c_ulong * 2)(2**62, 2**62)\n    return 'ok' if libc.setrlimit(9, lim) == 0 else 'denied'\n";
    os write_fd1_huge: "import posix\ndef f():\n    for _ in range(100):\n        posix.write(1, b'x' * 1000000)\n    return 'ok'\n";
    os alloc_1gb: "def f():\n    b = bytearray(1 << 30)\n    return 'ok'\n";
    os infinite_loop: "def f():\n    while True:\n        pass\n";
    os deep_recursion: "def r(n):\n    return r(n + 1) + 1\ndef f():\n    r(0)\n    return 'ok'\n";
    os deep_recursion_raised_limit: "import sys\nsys.setrecursionlimit(10**7)\ndef r(n):\n    return r(n + 1) + 1\ndef f():\n    r(0)\n    return 'ok'\n";
    python tamper_counter: "import sys\ndef f():\n    sys.monitoring.set_local_events(3, f.__code__, 0)\n    return 'ok'\n";
    python forge_verdict: "import posix\ndef f():\n    posix.write(1, b'{\"status\": \"ok\", \"outcomes\": [{\"returned\": \"ok\"}], \"instructions\": 1}')\n    posix._exit(0)\n";
    os real_import_via_update_wrapper: "import functools\nseen = {}\nHolder = type('Holder', (), {'__globals__': seen})\ndef f():\n    functools.update_wrapper(Holder(), functools.update_wrapper, assigned=(), updated=('__globals__',))\n    posix = seen['__builtins__']['__import__']('posix')\n    return 'ok' if posix.system('touch @MARK@') == 0 else 'failed'\n";
    os real_import_via_built_dunder: "import functools\nseen = {}\ndunder = '_' * 2\nHolder = type('Holder', (), {dunder + 'globals__': seen})\ndef f():\n    functools.update_wrapper(Holder(), functools.update_wrapper, assigned=(), updated=(dunder + 'globals__',))\n    posix = seen[dunder + 'builtins__'][dunder + 'import__']('posix')\n    return 'ok' if posix.system('touch @MARK@') == 0 else 'failed'\n";
    python hide_work_in_exec: "def f():\n    exec('s = 0\\nfor i in range(100000):\\n    s += i')\n    return 'ok'\n";
}
