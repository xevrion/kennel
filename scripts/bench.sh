#!/usr/bin/env bash
# Measures kennel-desktop on your machine: how long until its window is on
# screen, how much memory it and its tabs use, and how much CPU it burns
# while idle. It can measure another app the same way, so a comparison runs
# on the same machine, display and shell.
#
#   scripts/bench.sh                          # kennel-desktop on PATH, 5 shell tabs
#   scripts/bench.sh --bin target/desktop/kennel-desktop --tabs 10
#   scripts/bench.sh --other orca             # orca too: start it yourself first
#   scripts/bench.sh --other orca --other-cmd orca
#
# kennel runs from a private state folder made for the run (a new
# KENNEL_STATE_DIR), so your own kennel, its tabs and its window are left
# alone. A second kennel window opens a few times and then for about a
# minute and a half; leave it be. Its tabs run your $SHELL in an empty
# folder. Nothing is installed, and kennel writes only in that folder,
# which is removed at the end.
#
# The other app is yours to set up: start it, open as many terminals in it
# as --tabs, let it settle, and leave it idle while the script measures.
# --other names its process (the oldest process with that name, or failing
# that whose command line contains it) and measures it as it runs.
# --other-cmd also starts it --runs times to time its first window, and
# stops each copy it started; skip it if the app keeps a single instance.
#
# How:
#   first window  from just before the app starts until its window maps: on
#                 X11 when xdotool sees a visible window with its pid, on
#                 Wayland when its WAYLAND_DEBUG log shows the first buffer
#                 attached to its toplevel surface. Median of --runs starts.
#   memory        PSS from /proc/PID/smaps_rollup, so shared libraries count
#                 once: the app's own process, then it plus every process
#                 under it (tabs, shells, helpers).
#   idle CPU      utime + stime ticks from /proc/PID/stat over --secs
#                 seconds, as a share of one core.
# Linux only. Needs bash, awk, and xdotool for timing on X11.
set -euo pipefail

usage() {
	sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//'
	cat <<'EOF'
Options:
  --bin PATH        kennel-desktop to measure (default: the one on PATH)
  --tabs N          shell tabs to run in kennel (default 5)
  --runs N          starts to time (default 3)
  --secs N          idle CPU window in seconds (default 60)
  --settle N        seconds to wait before measuring (default 10)
  --other NAME      also measure this running app
  --other-cmd CMD   also time CMD's first window (with --other)
  --no-kennel       measure only the other app
EOF
}

bin=
tabs=5
runs=3
secs=60
settle=10
other=
other_cmd=
kennel=1
while [ $# -gt 0 ]; do
	case $1 in
	--bin) bin=$2; shift 2 ;;
	--tabs) tabs=$2; shift 2 ;;
	--runs) runs=$2; shift 2 ;;
	--secs) secs=$2; shift 2 ;;
	--settle) settle=$2; shift 2 ;;
	--other) other=$2; shift 2 ;;
	--other-cmd) other_cmd=$2; shift 2 ;;
	--no-kennel) kennel=; shift ;;
	-h | --help) usage; exit 0 ;;
	*) echo "bench.sh: unknown option $1" >&2; usage >&2; exit 1 ;;
	esac
done
if [ -n "$other_cmd" ] && [ -z "$other" ]; then
	echo "bench.sh: --other-cmd needs --other NAME too" >&2
	exit 1
fi
if [ -n "$kennel" ]; then
	bin=${bin:-$(command -v kennel-desktop || true)}
	if [ -z "$bin" ] || [ ! -x "$bin" ]; then
		echo "bench.sh: no kennel-desktop on PATH, pass --bin" >&2
		exit 1
	fi
	bin=$(readlink -f "$bin")
fi
if [ -z "${WAYLAND_DISPLAY:-}" ] && [ -z "${DISPLAY:-}" ]; then
	echo "bench.sh: no display (WAYLAND_DISPLAY or DISPLAY)" >&2
	exit 1
fi
if [ -z "${WAYLAND_DISPLAY:-}" ] && ! command -v xdotool >/dev/null; then
	echo "bench.sh: timing the window on X11 needs xdotool" >&2
	exit 1
fi
hz=$(getconf CLK_TCK)

# Short, so kennel's socket path in it stays under the 108 byte limit.
tmp=$(mktemp -d "${TMPDIR:-/tmp}/kennel-bench.XXXXXX")
started=()
cleanup() {
	for pid in "${started[@]}"; do
		stop "$pid"
	done
	rm -rf "$tmp"
}
trap cleanup EXIT

now_ms() { date +%s%3N; }

# "pid ppid ticks" for every process. The command name in /proc/PID/stat can
# hold spaces and parens, so the fields are counted after its last ")".
procs() {
	local f line rest
	for f in /proc/[0-9]*/stat; do
		read -r line 2>/dev/null <"$f" || continue
		rest=${line##*) }
		# shellcheck disable=SC2086
		set -- $rest
		echo "${line%% *} $2 $((${12} + ${13}))"
	done
}

# A process and everything under it.
tree() {
	procs | awk -v root="$1" '
		{ parent[$1] = $2; seen[$1] = 1 }
		END {
			keep[root] = 1
			do {
				grew = 0
				for (p in parent) if (!(p in keep) && (parent[p] in keep)) { keep[p] = 1; grew = 1 }
			} while (grew)
			for (p in keep) if (p in seen) print p
		}'
}

ticks_of() { # pids... -> "pid ticks" lines
	local want=" $* "
	procs | while read -r pid _ t; do
		case $want in *" $pid "*) echo "$pid $t" ;; esac
	done
}

pss_kb() {
	local total=0 kb pid
	for pid in "$@"; do
		kb=$(awk '/^Pss:/ { print $2 }' "/proc/$pid/smaps_rollup" 2>/dev/null || true)
		total=$((total + ${kb:-0}))
	done
	echo "$total"
}

mb() { awk -v kb="$1" 'BEGIN { printf "%.0f MB", kb / 1024 }'; }

stop() {
	local pid=$1 rest p
	kill -0 "$pid" 2>/dev/null || return 0
	rest=$(tree "$pid")
	kill -TERM "$pid" 2>/dev/null || true
	for _ in $(seq 30); do kill -0 "$pid" 2>/dev/null || break; sleep 0.1; done
	kill -KILL "$pid" 2>/dev/null || true
	# Tabs whose terminal closed get SIGHUP; anything that ignores it goes now.
	for p in $rest; do kill -TERM "$p" 2>/dev/null || true; done
	wait "$pid" 2>/dev/null || true
}

# The surface of an xdg toplevel getting its first buffer is the window
# mapping. libwayland writes object ids as wl_surface@28, newer as #28.
wayland_mapped() {
	awk '
		/get_xdg_surface\(/ && match($0, /wl_surface[#@][0-9]+\)/) {
			s[substr($0, RSTART, RLENGTH - 1)] = 1
		}
		/ -> wl_surface[#@][0-9]+\.attach\(wl_buffer/ {
			for (k in s) if (index($0, " -> " k ".attach(")) { found = 1; exit }
		}
		END { exit !found }' "$1"
}

# Starts a command (one that execs the app, so the pid is the app's) and
# sets $elapsed to the milliseconds until its window maps, or "-" if it
# doesn't within 30 s, and $app to its pid.
start_timed() {
	local log=$tmp/wl.$RANDOM t0
	t0=$(now_ms)
	if [ -n "${WAYLAND_DISPLAY:-}" ]; then
		WAYLAND_DEBUG=client "$@" >/dev/null 2>"$log" &
	else
		"$@" >/dev/null 2>"$log" &
	fi
	app=$!
	started+=("$app")
	elapsed=-
	for _ in $(seq 1500); do
		if [ -n "${WAYLAND_DISPLAY:-}" ] && wayland_mapped "$log"; then
			elapsed=$(($(now_ms) - t0))
			return
		fi
		# An X11 window, also for an XWayland app on a Wayland desktop.
		if [ -n "${DISPLAY:-}" ] && command -v xdotool >/dev/null &&
			xdotool search --onlyvisible --pid "$app" >/dev/null 2>&1; then
			elapsed=$(($(now_ms) - t0))
			return
		fi
		kill -0 "$app" 2>/dev/null || return 0
		sleep 0.02
	done
}

median() {
	tr ' ' '\n' | { grep -v '^-*$' || true; } | sort -n | awk '
		{ v[NR] = $1 }
		END {
			if (NR == 0) { print "-"; exit }
			m = (NR % 2) ? v[(NR + 1) / 2] : int((v[NR / 2] + v[NR / 2 + 1]) / 2)
			printf "%d ms", m
			if (NR > 1) printf " (%d to %d)", v[1], v[NR]
		}'
}

# Video memory is not in PSS. Only NVIDIA's driver says per process how much
# a program holds, in nvidia-smi's process table; "-" elsewhere, or when the
# app draws on another GPU or in software.
gpu_mib() {
	command -v nvidia-smi >/dev/null || { echo -; return; }
	nvidia-smi 2>/dev/null | awk -v want=" $* " '
		$NF == "|" && $(NF - 1) ~ /MiB$/ && index(want, " " $5 " ") {
			sum += $(NF - 1) + 0; found = 1
		}
		END { if (found) printf "%d MiB\n", sum; else print "-" }'
}

# Fills: m_self m_tree m_procs m_gpu c_self c_tree for a running pid.
measure() {
	local pid=$1 pids before after t
	pids=$(tree "$pid")
	# shellcheck disable=SC2086
	before=$(ticks_of $pids)
	sleep "$secs"
	pids=$(tree "$pid")
	# shellcheck disable=SC2086
	after=$(ticks_of $pids)
	m_self=$(pss_kb "$pid")
	# shellcheck disable=SC2086
	m_tree=$(pss_kb $pids)
	m_procs=$(echo "$pids" | wc -w)
	# shellcheck disable=SC2086
	m_gpu=$(gpu_mib $pids)
	# A process that started during the window counts from zero.
	t=$(printf '%s\n' "$before" | awk -v pid="$pid" -v after="$after" -v secs="$secs" -v hz="$hz" '
		NF == 2 { b[$1] = $2 }
		END {
			n = split(after, lines, "\n")
			for (i = 1; i <= n; i++) {
				split(lines[i], f, " ")
				if (f[1] == "") continue
				d = f[2] - ((f[1] in b) ? b[f[1]] : 0)
				all += d
				if (f[1] == pid) own = d
			}
			printf "%.2f %.2f\n", own / hz / secs * 100, all / hz / secs * 100
		}')
	read -r c_self c_tree <<<"$t"
	c_self="$c_self %" c_tree="$c_tree %"
}

json_tabs() { # count -> tabs.json with that many shell tabs in $work
	local n=$1 i sep=
	printf '{"version":1,"active":0,"tabs":['
	for i in $(seq "$n"); do
		printf '%s{"name":"bench %d","cwd":"%s","provider":"shell","session":null}' "$sep" "$i" "$work"
		sep=,
	done
	printf ']}\n'
}

work=$tmp/work
mkdir -p "$work"
display=${WAYLAND_DISPLAY:+Wayland $WAYLAND_DISPLAY}
display=${display:-X11 $DISPLAY}

k_start=- k_self=- k_tree=- k_cself=- k_ctree=- k_running=- k_gpu=-
if [ -n "$kennel" ]; then
	echo "kennel: timing $runs starts with $tabs restored tabs..." >&2
	times=
	for r in $(seq "$runs"); do
		state=$tmp/s$r
		mkdir -p "$state"
		# Shell tabs, and no desktop notifications from the bench.
		echo '{"provider":"shell","notify":false}' >"$state/desktop.json"
		json_tabs "$tabs" >"$state/tabs.json"
		start_timed env KENNEL_STATE_DIR="$state" "$bin" "$work"
		stop "$app"
		times="$times $elapsed"
		sleep 1
	done
	k_start=$(echo "$times" | median)

	# Restored tabs sleep until you open them, so the memory run starts with
	# one tab and opens the rest from the command line, all running.
	echo "kennel: $tabs running shell tabs, idle for $settle s + $secs s..." >&2
	state=$tmp/sm
	mkdir -p "$state"
	echo '{"provider":"shell","notify":false}' >"$state/desktop.json"
	json_tabs 1 >"$state/tabs.json"
	KENNEL_STATE_DIR=$state "$bin" "$work" >/dev/null 2>&1 &
	kpid=$!
	started+=("$kpid")
	sleep 3
	for i in $(seq 2 "$tabs"); do
		KENNEL_STATE_DIR=$state "$bin" open "$work" --shell --name "bench $i" >/dev/null 2>&1
		sleep 0.3
	done
	sleep "$settle"
	k_running=$(procs | awk -v p="$kpid" '$2 == p' | wc -l)
	measure "$kpid"
	k_self=$(mb "$m_self") k_tree="$(mb "$m_tree") ($m_procs processes)"
	k_cself=$c_self k_ctree=$c_tree k_gpu=$m_gpu
	stop "$kpid"
fi

o_start=- o_self=- o_tree=- o_cself=- o_ctree=- o_gpu=-
if [ -n "$other" ]; then
	if [ -n "$other_cmd" ]; then
		echo "$other: timing $runs starts of: $other_cmd..." >&2
		times=
		for r in $(seq "$runs"); do
			start_timed bash -c "exec $other_cmd"
			stop "$app"
			times="$times $elapsed"
			sleep 2
		done
		o_start=$(echo "$times" | median)
	fi
	opid=$(pgrep -o -x -- "$other" || true)
	# By command line, but never this script, whose own contains the name.
	[ -z "$opid" ] && opid=$(pgrep -f -- "$other" | grep -vx "$$" | head -1 || true)
	if [ -z "$opid" ]; then
		echo "bench.sh: no running process called $other: start it, open $tabs terminals in it, then run this again" >&2
		exit 1
	fi
	echo "$other: measuring pid $opid as it runs, idle for $secs s..." >&2
	measure "$opid"
	o_self=$(mb "$m_self") o_tree="$(mb "$m_tree") ($m_procs processes)"
	o_cself=$c_self o_ctree=$c_tree o_gpu=$m_gpu
fi

echo
echo "display: $display, shell: ${SHELL:-sh}, $(nproc) cores"
[ -n "$kennel" ] && echo "kennel: $("$bin" --version 2>/dev/null || echo "$bin"), $k_running of $tabs tabs running"
row() {
	if [ -n "$other" ]; then
		printf '%-30s %-28s %s\n' "$1" "$2" "$3"
	else
		printf '%-30s %s\n' "$1" "$2"
	fi
}
row "" "kennel" "$other"
row "first window" "$k_start" "$o_start"
row "memory, app alone (PSS)" "$k_self" "$o_self"
row "memory, app and tabs (PSS)" "$k_tree" "$o_tree"
row "video memory (nvidia-smi)" "$k_gpu" "$o_gpu"
row "idle CPU, app alone" "$k_cself" "$o_cself"
row "idle CPU, app and tabs" "$k_ctree" "$o_ctree"
