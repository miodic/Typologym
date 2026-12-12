#!/usr/bin/env bash
set -u

usage() {
    cat <<'EOF'
usage: scripts/geography-scrape.sh CHECKOUT [--deadline-days DAYS] [--spacing SECONDS] [--bin PATH] [--ipv4]

Fetches the long-run corpus into the checkout at CHECKOUT, one request per SECONDS (60 by default),
in three stages, so an early stop cuts the least important part:

  stage 1  geography countries and capitals   corpus/geography, the *-countries and *-capitals lines of sources.txt
  stage 2  the science list                   corpus/wikipedia, sources-remote.txt
  stage 3  geography regions                  corpus/geography, the *-regions lines of sources.txt

Each stage runs `corpus-fetch --persistent --skip-done` until a run ends with every article done
and `corpus-fetch --verify` finds every file clean, and then the next stage starts.
A fetcher that crashes restarts after 5 minutes, and a restart skips every finished article.
A stage whose run gives up an article for a permanent reason, such as a missing German article,
ends with that gap, and the log names the article.
The runner stops at the deadline, DAYS after its first start (14 by default), and deletes every file
that fails `--verify`, so the corpus holds only complete, verified files.
The deadline is kept in CHECKOUT/corpus/.scrape/deadline, so a restarted runner keeps the first one;
delete that file to start a new deadline.

--ipv4 makes the fetcher connect over IPv4 only, for a machine whose IPv6 route is unreachable.

The binary is CHECKOUT/corpus-fetch unless --bin names another. Build it as a static binary on a
machine with Rust, so the remote machine needs no toolchain:

  rustup target add x86_64-unknown-linux-musl
  CC_x86_64_unknown_linux_musl=x86_64-linux-musl-gcc \
      cargo build --release --target x86_64-unknown-linux-musl -p fetch
  scp target/x86_64-unknown-linux-musl/release/corpus-fetch REMOTE:CHECKOUT/corpus-fetch

The TLS library aws-lc-sys is C, so the musl build needs a musl C compiler such as
x86_64-linux-musl-gcc from musl-cross; a compiler with glibc headers fails at the link.
Without one, `cargo build --release -p fetch` builds a binary that needs the build
machine's glibc version or newer on the remote machine (`ldd --version` shows it).

Start it inside screen on the remote machine:

  screen -S typologym-scrape
  CHECKOUT/scripts/geography-scrape.sh CHECKOUT
  (detach with Ctrl-a d, reattach with `screen -r typologym-scrape`)
EOF
}

if [[ $# -lt 1 || $1 == -h || $1 == --help ]]; then
    usage
    exit 0
fi

checkout=$(realpath "$1")
shift
deadline_days=14
spacing=60
bin="$checkout/corpus-fetch"
family=()
while [[ $# -gt 0 ]]; do
    case $1 in
        --deadline-days) deadline_days=$2; shift 2 ;;
        --spacing) spacing=$2; shift 2 ;;
        --bin) bin=$(realpath "$2"); shift 2 ;;
        --ipv4) family=(--ipv4); shift ;;
        *) echo "error: \`$1\` is not an argument of geography-scrape.sh" >&2; usage >&2; exit 2 ;;
    esac
done

restart_pause=300
state="$checkout/corpus/.scrape"
log="$state/scrape.log"
geography="$checkout/corpus/geography"
wikipedia="$checkout/corpus/wikipedia"

for path in "$bin" "$geography/sources.txt" "$geography/domain.toml" "$wikipedia/sources-remote.txt" "$wikipedia/domain.toml"; do
    if [[ ! -e $path ]]; then
        echo "error: $path does not exist" >&2
        exit 2
    fi
done

mkdir -p "$state"
exec 9>"$state/lock"
if ! flock -n 9; then
    echo "error: another runner holds $state/lock" >&2
    exit 2
fi
echo $$ >"$state/runner.pid"

if [[ ! -s $state/deadline ]]; then
    echo $(( $(date +%s) + deadline_days * 86400 )) >"$state/deadline"
fi
deadline=$(cat "$state/deadline")

grep -E '^[a-z-]+-(countries|capitals):' "$geography/sources.txt" >"$state/stage1-sources.txt"
cp "$wikipedia/sources-remote.txt" "$state/stage2-sources.txt"
grep -E '^[a-z-]+-regions:' "$geography/sources.txt" >"$state/stage3-sources.txt"

say() {
    echo "$(date -u +%Y-%m-%dT%H:%M:%SZ) runner $*" | tee -a "$log"
}

child=0
stop() {
    say "event=stop reason=signal"
    if [[ $child -ne 0 ]]; then
        kill -TERM "$child" 2>/dev/null
        wait "$child" 2>/dev/null
    fi
    exit 130
}
trap stop INT TERM

fetcher() {
    "$bin" "$@" >>"$log" 2>&1 &
    child=$!
    wait "$child"
    local code=$?
    child=0
    return $code
}

pause() {
    sleep "$1" &
    child=$!
    wait "$child"
    child=0
}

stage_dir() {
    case $1 in
        2) echo "$wikipedia" ;;
        *) echo "$geography" ;;
    esac
}

run_stage() {
    local stage=$1
    local dir
    dir=$(stage_dir "$stage")
    local sources="$state/stage$stage-sources.txt"
    if [[ -e $state/stage$stage.done ]]; then
        say "event=stage-skip stage=$stage reason=done-before"
        return 0
    fi
    say "event=stage-start stage=$stage dir=$dir articles=$(( $(grep -cvE '^(#|$)' "$sources") * 2 ))"
    while true; do
        if (( $(date +%s) >= deadline )); then
            return 3
        fi
        fetcher --domain-dir "$dir" --sources "$sources" --persistent --skip-done \
            --spacing "$spacing" --deadline "$deadline" "${family[@]}"
        local code=$?
        say "event=fetcher-exit stage=$stage code=$code"
        case $code in
            0 | 1)
                fetcher --verify --delete --domain-dir "$dir" --sources "$sources"
                local verified=$?
                if [[ $verified -eq 0 ]]; then
                    touch "$state/stage$stage.done"
                    say "event=stage-done stage=$stage verify=clean"
                    return 0
                fi
                if [[ $code -eq 1 ]]; then
                    echo "gaps" >"$state/stage$stage.done"
                    say "event=stage-done stage=$stage verify=gaps hint=\"grep given-up $log\""
                    return 0
                fi
                say "event=refetch stage=$stage reason=verify-deleted-files"
                pause "$spacing"
                ;;
            2)
                say "event=stop reason=setup-error stage=$stage hint=\"tail $log\""
                return 2
                ;;
            3)
                return 3
                ;;
            *)
                say "event=restart stage=$stage reason=crash code=$code pause_s=$restart_pause"
                pause "$restart_pause"
                ;;
        esac
    done
}

finish_deadline() {
    say "event=deadline reached=$(date -u -d "@$deadline" +%Y-%m-%dT%H:%M:%SZ)"
    for stage in 1 2 3; do
        fetcher --verify --delete --domain-dir "$(stage_dir "$stage")" --sources "$state/stage$stage-sources.txt"
        say "event=deadline-verify stage=$stage code=$?"
    done
    say "event=stop reason=deadline"
    exit 3
}

cat <<EOF
Runner started, pid $$, deadline $(date -u -d "@$deadline" +%Y-%m-%dT%H:%M:%SZ), spacing ${spacing}s.
Log: $log
Watch:   tail -f $log | grep -E '^(progress|queue|cadence|run |done|verified|given-up|20)'
Status:  grep -E 'runner|^done|^verified' $log | tail
Stop:    kill $$   (or Ctrl-c in this screen window); the files stay complete, and a restart continues.
EOF

say "event=start pid=$$ deadline=$deadline spacing_s=$spacing bin=$bin ipv4_only=${#family[@]}"
for stage in 1 2 3; do
    run_stage "$stage"
    case $? in
        0) ;;
        3) finish_deadline ;;
        *) say "event=stop reason=error stage=$stage"; exit 2 ;;
    esac
done
say "event=finished stages=3"
exit 0
