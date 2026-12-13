#!/usr/bin/env bash
set -euo pipefail

usage() {
	cat <<'EOF'
Usage: ./uninstall.sh [--purge] [--init systemd|openrc] [--dry-run]

Stops and removes the Typologym server and judge services with sudo, and
every file install.sh installed, the Python copy and the problems included.
The player data in /var/lib/typologym stays unless --purge is given.

  --purge         also delete /var/lib/typologym and every player's history
  --init SYSTEM   use systemd or openrc instead of detecting the init system
  --dry-run       print every command that would run, and run none of them
EOF
}

die() {
	printf 'uninstall.sh: %s\n' "$1" >&2
	exit 1
}

dry_run=0
run() {
	printf '+ %s\n' "$*"
	if [ "$dry_run" -eq 0 ]; then
		"$@"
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

purge=0
init=""
while [ "$#" -gt 0 ]; do
	case "$1" in
	--purge)
		purge=1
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

data=/var/lib/typologym

case "$init" in
systemd)
	for service in typologym typologym-judge; do
		root_if_exists "/etc/systemd/system/$service.service" systemctl disable --now "$service"
	done
	root rm -f /etc/systemd/system/typologym.service /etc/systemd/system/typologym-judge.service
	root systemctl daemon-reload
	;;
openrc)
	for service in typologym typologym-judge; do
		root_if_exists "/etc/init.d/$service" rc-service --ifstarted "$service" stop
		root_if_exists "/etc/runlevels/default/$service" rc-update del "$service" default
	done
	root rm -f /etc/init.d/typologym /etc/init.d/typologym-judge
	;;
esac

root rm -f /usr/local/bin/typologym /usr/local/bin/typologym-judge
root rm -rf /usr/local/share/typologym /run/typologym

if [ "$purge" -eq 1 ]; then
	root rm -rf "$data"
fi

if [ "$dry_run" -eq 1 ]; then
	printf '\nDry run: nothing was removed.\n'
elif [ "$purge" -eq 1 ]; then
	printf '\nTypologym and its player data are removed.\n'
else
	printf '\nTypologym is removed. The player data stays in %s; uninstall.sh --purge deletes it.\n' "$data"
fi
