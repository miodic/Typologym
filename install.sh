#!/usr/bin/env bash
set -euo pipefail

usage() {
	cat <<'EOF'
Usage: ./install.sh [--user NAME] [--lan] [--init systemd|openrc] [--dry-run]

Builds Typologym as the current user and installs it with sudo as a service
on port 8976, beside the judge service that runs coding submissions with a
Python from uv. A rerun upgrades the installation and keeps the player data.

  --user NAME     run both services as the existing user NAME (default: you)
  --lan           homeserver mode: listen on every interface, not only localhost
  --init SYSTEM   use systemd or openrc instead of detecting the init system
  --dry-run       print every command that would run, and run none of them
EOF
}

die() {
	printf 'install.sh: %s\n' "$1" >&2
	exit 1
}

dry_run=0
run() {
	printf '+ %s\n' "$*"
	if [ "$dry_run" -eq 0 ]; then
		"$@"
	fi
}

run_in() {
	local dir="$1"
	shift
	printf '+ (cd %s && %s)\n' "$dir" "$*"
	if [ "$dry_run" -eq 0 ]; then
		(cd "$dir" && "$@")
	fi
}

root() {
	run sudo "$@"
}

root_if_exists() {
	local path="$1"
	shift
	if [ "$dry_run" -eq 1 ]; then
		printf '+ sudo %s    (only if %s exists)\n' "$*" "$path"
	elif [ -e "$path" ] || [ -L "$path" ]; then
		root "$@"
	fi
}

root_unless_exists() {
	local path="$1"
	shift
	if [ "$dry_run" -eq 1 ]; then
		printf '+ sudo %s    (only if %s is missing)\n' "$*" "$path"
	elif [ ! -e "$path" ] && [ ! -L "$path" ]; then
		root "$@"
	fi
}

service_user=""
lan=0
init=""
while [ "$#" -gt 0 ]; do
	case "$1" in
	--user)
		[ "$#" -ge 2 ] || die "--user needs a user name"
		service_user="$2"
		shift 2
		;;
	--lan)
		lan=1
		shift
		;;
	--init)
		[ "$#" -ge 2 ] || die "--init needs systemd or openrc"
		init="$2"
		shift 2
		;;
	--dry-run)
		dry_run=1
		shift
		;;
	-h | --help)
		usage
		exit 0
		;;
	*)
		usage >&2
		die "unknown argument $1"
		;;
	esac
done

if [ "$(id -u)" -eq 0 ]; then
	die "refusing to run as root because the build would run as root; run ./install.sh as your normal user and it calls sudo for the install"
fi

cd "$(dirname "$0")"
[ -f packaging/typologym.service ] || die "packaging/typologym.service is missing; run install.sh from a checkout of the Typologym repository"

for tool in cargo trunk; do
	command -v "$tool" >/dev/null || die "$tool was not found; install rustup, then run 'cargo install trunk --locked'"
done
command -v uv >/dev/null || die "uv was not found; install it from https://docs.astral.sh/uv/ to let install.sh fetch the Python that the judge runs"
command -v sudo >/dev/null || die "sudo was not found; install sudo to let install.sh copy files into the system"

if [ -z "$service_user" ]; then
	service_user="$(id -un)"
fi
id -u "$service_user" >/dev/null 2>&1 || die "user $service_user does not exist; create it first, install.sh never creates a user"
service_group="$(id -gn "$service_user")"

case "$init" in
"")
	if [ -d /run/systemd/system ]; then
		init=systemd
	elif command -v openrc-run >/dev/null; then
		init=openrc
	else
		die "found neither systemd nor OpenRC; pass --init systemd or --init openrc"
	fi
	;;
systemd | openrc) ;;
*) die "--init takes systemd or openrc, not $init" ;;
esac

if [ "$lan" -eq 1 ]; then
	args="--lan"
	mode="homeserver: port 8976 on every network interface"
else
	args=""
	mode="local: http://localhost:8976"
fi

bin=/usr/local/bin/typologym
judge_bin=/usr/local/bin/typologym-judge
share=/usr/local/share/typologym
data=/var/lib/typologym
target="${CARGO_TARGET_DIR:-target}"
case "$target" in
/*) python_build="$target/python" ;;
*) python_build="$PWD/$target/python" ;;
esac
case "$init" in
systemd)
	template=packaging/typologym.service
	judge_template=packaging/typologym-judge.service
	service_file=/etc/systemd/system/typologym.service
	judge_service_file=/etc/systemd/system/typologym-judge.service
	;;
openrc)
	template=packaging/typologym.openrc
	judge_template=packaging/typologym-judge.openrc
	service_file=/etc/init.d/typologym
	judge_service_file=/etc/init.d/typologym-judge
	;;
esac

run cargo build --release --locked -p server -p judge
run_in crates/web trunk build --release
run env UV_PYTHON_INSTALL_DIR="$python_build" uv python install --no-bin 3.13

if [ "$dry_run" -eq 0 ]; then
	[ -x "$target/release/typologym" ] || die "the build left no binary at $target/release/typologym"
	[ -x "$target/release/typologym-judge" ] || die "the build left no binary at $target/release/typologym-judge"
	[ -f crates/web/dist/index.html ] || die "the build left no site at crates/web/dist/index.html"
	[ -d corpus ] || die "the corpus directory corpus/ is missing from the checkout"
	[ -d problems ] || die "the problems directory problems/ is missing from the checkout"
	python_dir="$(
		for candidate in "$python_build"/cpython-3.13.*-linux-*; do
			if [ -d "$candidate" ] && [ ! -L "$candidate" ] && [ -x "$candidate/bin/python3.13" ]; then
				basename "$candidate"
			fi
		done | sort -V | tail -n 1
	)"
	[ -n "$python_dir" ] || die "uv left no CPython 3.13 in $python_build; delete that directory and run install.sh again"
else
	python_dir="cpython-3.13.<patch>-linux-<arch>-gnu"
fi
python="$share/python/$python_dir/bin/python3.13"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
rendered="$work/$(basename "$template")"
judge_rendered="$work/$(basename "$judge_template")"
sed -e "s|@USER@|$service_user|g" -e "s|@ARGS@|$args|g" "$template" >"$rendered"
sed -e "s|@USER@|$service_user|g" -e "s|@PYTHON@|$python|g" "$judge_template" >"$judge_rendered"

cat <<EOF

About to install with sudo:
  binaries  $bin, $judge_bin
  site      $share/site
  corpus    $share/corpus
  problems  $share/problems
  python    $share/python/$python_dir
  data      $data (owned by $service_user, kept on upgrade)
  services  $judge_service_file and $service_file
            ($init, enabled at boot, both run as $service_user)
  mode      $mode

EOF
if [ "$dry_run" -eq 1 ]; then
	for pair in "$judge_service_file:$judge_rendered" "$service_file:$rendered"; do
		printf 'The service file %s would read:\n\n' "${pair%%:*}"
		sed 's/^/    /' "${pair#*:}"
		printf '\n'
	done
fi

case "$init" in
systemd)
	root_if_exists "$service_file" systemctl stop typologym
	root_if_exists "$judge_service_file" systemctl stop typologym-judge
	;;
openrc)
	root_if_exists "$service_file" rc-service --ifstarted typologym stop
	root_if_exists "$judge_service_file" rc-service --ifstarted typologym-judge stop
	;;
esac

root install -m 0755 "$target/release/typologym" "$bin"
root install -m 0755 "$target/release/typologym-judge" "$judge_bin"
root rm -rf "$share/site" "$share/corpus" "$share/problems" "$share/python"
root install -d -m 0755 "$share" "$share/python"
root cp -R crates/web/dist "$share/site"
root install -d -m 0755 "$share/corpus"
root sh -c 'tar -C "$1" --exclude="*/.*" --exclude="*/sources-remote.txt" -cf - . | tar -C "$2" -xf -' sh corpus "$share/corpus"
root cp -R problems "$share/problems"
root cp -R "$python_build/$python_dir" "$share/python/$python_dir"
root chmod -R u=rwX,go=rX "$share"
root install -d -m 0750 "$data"
root chown -R "$service_user:$service_group" "$data"

case "$init" in
systemd)
	root install -m 0644 "$judge_rendered" "$judge_service_file"
	root install -m 0644 "$rendered" "$service_file"
	root systemctl daemon-reload
	root systemctl enable --now typologym-judge
	root systemctl enable --now typologym
	;;
openrc)
	root install -m 0755 "$judge_rendered" "$judge_service_file"
	root install -m 0755 "$rendered" "$service_file"
	root_unless_exists /etc/runlevels/default/typologym-judge rc-update add typologym-judge default
	root_unless_exists /etc/runlevels/default/typologym rc-update add typologym default
	root rc-service typologym-judge start
	root rc-service typologym start
	;;
esac

if [ "$dry_run" -eq 1 ]; then
	printf '\nDry run: nothing was installed.\n'
else
	printf '\nTypologym is installed and running (%s).\n' "$mode"
fi
