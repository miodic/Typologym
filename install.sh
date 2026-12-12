#!/usr/bin/env bash
set -euo pipefail

usage() {
	cat <<'EOF'
Usage: ./install.sh [--user NAME] [--lan] [--init systemd|openrc] [--dry-run]

Builds Typologym as the current user and installs it with sudo as a service
on port 8976. A rerun upgrades the installation and keeps the player data.

  --user NAME     run the service as the existing user NAME (default: you)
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
share=/usr/local/share/typologym
data=/var/lib/typologym
target="${CARGO_TARGET_DIR:-target}"
case "$init" in
systemd)
	template=packaging/typologym.service
	service_file=/etc/systemd/system/typologym.service
	;;
openrc)
	template=packaging/typologym.openrc
	service_file=/etc/init.d/typologym
	;;
esac

run cargo build --release --locked -p server
run_in crates/web trunk build --release

if [ "$dry_run" -eq 0 ]; then
	[ -x "$target/release/typologym" ] || die "the build left no binary at $target/release/typologym"
	[ -f crates/web/dist/index.html ] || die "the build left no site at crates/web/dist/index.html"
	[ -d corpus ] || die "the corpus directory corpus/ is missing from the checkout"
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
rendered="$work/$(basename "$template")"
sed -e "s|@USER@|$service_user|g" -e "s|@ARGS@|$args|g" "$template" >"$rendered"

cat <<EOF

About to install with sudo:
  binary    $bin
  site      $share/site
  corpus    $share/corpus
  data      $data (owned by $service_user, kept on upgrade)
  service   $service_file ($init, enabled at boot, runs as $service_user)
  mode      $mode

EOF
if [ "$dry_run" -eq 1 ]; then
	printf 'The service file %s would read:\n\n' "$service_file"
	sed 's/^/    /' "$rendered"
	printf '\n'
fi

case "$init" in
systemd) root_if_exists "$service_file" systemctl stop typologym ;;
openrc) root_if_exists "$service_file" rc-service --ifstarted typologym stop ;;
esac

root install -m 0755 "$target/release/typologym" "$bin"
root rm -rf "$share/site" "$share/corpus"
root install -d -m 0755 "$share"
root cp -R crates/web/dist "$share/site"
root cp -R corpus "$share/corpus"
root chmod -R u=rwX,go=rX "$share"
root install -d -m 0750 "$data"
root chown -R "$service_user:$service_group" "$data"

case "$init" in
systemd)
	root install -m 0644 "$rendered" "$service_file"
	root systemctl daemon-reload
	root systemctl enable --now typologym
	;;
openrc)
	root install -m 0755 "$rendered" "$service_file"
	root_unless_exists /etc/runlevels/default/typologym rc-update add typologym default
	root rc-service typologym start
	;;
esac

if [ "$dry_run" -eq 1 ]; then
	printf '\nDry run: nothing was installed.\n'
else
	printf '\nTypologym is installed and running (%s).\n' "$mode"
fi
