#!/usr/bin/env bash
# Runs kennel for hours with agent tabs at work, and checks that it stays the
# same size: that kennel at the end of the run uses what it used at the
# start, and holds no more open files or threads.
#
#   scripts/soak.sh                          # 10 tabs for 8 hours, kennel-desktop on PATH
#   scripts/soak.sh --bin PATH --hours 1     # another build, a shorter run
#   scripts/soak.sh --pid PID --hours 2      # a kennel you started yourself
#   scripts/soak.sh --dry-run                # what it would do, starting nothing
#   scripts/soak.sh --self-test              # a short check of this script, no window
#
# kennel runs from a state folder made for the run (KENNEL_STATE_DIR) with a
# made-up HOME, CLAUDE_CONFIG_DIR and CODEX_HOME, so your own kennel, tabs
# and sessions are left alone. Its tabs run scripts/soak-agent.sh, a stand-in
# that prints what claude prints while it works (status reports, a spinner
# in synchronized updates, long answers, screens cleared and painted again)
# and writes one small file per round in its own empty folder. No real agent
# runs, so no plan's limit is used. kennel's window opens once: put another
# window in front of it and leave it there, since a kennel in the
# background is the case that has to stay flat.
#
# With --pid it starts nothing and stops nothing: it watches that process
# and everything under it, for a kennel set up by hand.
#
# How:
#   memory   kennel's own process, then it and every process under it. On
#            Linux PSS from /proc/PID/smaps_rollup, so a library shared by
#            several processes counts once; on macOS the physical footprint
#            that `footprint` reports, what Activity Monitor shows.
#   files    kennel's open file descriptors (/proc/PID/fd, or lsof on macOS).
#   threads  kennel's threads (/proc/PID/status, or ps -M on macOS).
#   CPU      kennel's CPU time from ps, as a share of one core.
# A sample every --every seconds goes in samples.csv. At the end the run is
# cut in two halves, and it fails when the second half's median memory is
# more than --grow percent and --floor MB over the first's, or the files or
# threads climbed. It writes summary.md (a Markdown table) and memory.svg
# (kennel's memory over the run) next to the samples.
# Linux and macOS. Needs bash, awk and ps; on macOS footprint and lsof, which
# come with the system.
set -euo pipefail

usage() {
	sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//'
	cat <<'EOF'
Options:
  --bin PATH     kennel-desktop to run (default: the one on PATH)
  --pid PID      watch this running kennel instead of starting one
  --tabs N       agent tabs to run (default 10)
  --hours H      how long, decimals allowed (default 8)
  --every N      seconds between samples (default 60)
  --grow PCT     memory growth that fails the run, percent (default 10)
  --floor MB     ... and at least this much, so a few MB never fails it (default 20)
  --out DIR      where the samples and summary go (default: a new folder in $TMPDIR)
  --dry-run      print the plan and the files it would write, check the tools, exit
  --self-test    check the sampling and the verdict on a stand-in, then exit
EOF
}

bin=
pid=
tabs=10
hours=8
every=60
grow=10
floor=20
out=
mode=run
while [ $# -gt 0 ]; do
	case $1 in
	--bin) bin=$2; shift 2 ;;
	--pid) pid=$2; shift 2 ;;
	--tabs) tabs=$2; shift 2 ;;
	--hours) hours=$2; shift 2 ;;
	--every) every=$2; shift 2 ;;
	--grow) grow=$2; shift 2 ;;
	--floor) floor=$2; shift 2 ;;
	--out) out=$2; shift 2 ;;
	--dry-run) mode=dry; shift ;;
	--self-test) mode=test; shift ;;
	-h | --help) usage; exit 0 ;;
	*) echo "soak.sh: unknown option $1" >&2; usage >&2; exit 1 ;;
	esac
done

here=$(cd "$(dirname "$0")" && pwd)
agent=$here/soak-agent.sh

# What differs between the systems: how memory, open files and threads are
# read. Everything else below uses ps and awk the same way on both.
system=$(uname -s)
case $system in
Linux)
	system_name=Linux
	memory_name="PSS"
	mem_kb() { awk '/^Pss:/ { print $2; exit }' "/proc/$1/smaps_rollup" 2>/dev/null || true; }
	fds_of() { find "/proc/$1/fd" -mindepth 1 -maxdepth 1 2>/dev/null | wc -l | tr -d ' '; }
	threads_of() { awk '/^Threads:/ { print $2 }' "/proc/$1/status" 2>/dev/null || true; }
	needs() { [ -r /proc/self/smaps_rollup ] || { echo "soak.sh: this kernel has no /proc/PID/smaps_rollup (Linux 4.14 or later)" >&2; return 1; }; }
	;;
Darwin)
	system_name=macOS
	memory_name="physical footprint"
	mem_kb() {
		footprint "$1" 2>/dev/null | awk '
			{
				for (i = 1; i < NF; i++) if ($i == "Footprint:") {
					v = $(i + 1); u = $(i + 2); found = 1; exit
				}
			}
			END {
				if (!found) exit
				m = (u == "B") ? 1 / 1024 : (u == "KB") ? 1 : (u == "MB") ? 1024 : (u == "GB") ? 1048576 : 0
				printf "%d\n", v * m
			}' || true
	}
	fds_of() { lsof -n -P -p "$1" 2>/dev/null | awk 'NR > 1' | wc -l | tr -d ' '; }
	threads_of() { ps -M -p "$1" 2>/dev/null | awk 'NR > 1' | wc -l | tr -d ' '; }
	needs() {
		local tool
		for tool in footprint lsof; do
			command -v "$tool" >/dev/null || { echo "soak.sh: macOS's $tool is missing" >&2; return 1; }
		done
	}
	;;
*)
	echo "soak.sh: runs on Linux and macOS, not $system" >&2
	exit 1
	;;
esac

# A process and everything under it, from ps, which both systems have.
tree() {
	ps -A -o pid= -o ppid= | awk -v root="$1" '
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

# CPU time in seconds. ps writes it as M:SS.cc on macOS and [DD-]HH:MM:SS
# on Linux; both are fields of 60 with an optional day in front.
cpu_secs() {
	ps -o time= -p "$1" 2>/dev/null | awk '
		{
			t = $1; d = 0
			if (index(t, "-")) { split(t, a, "-"); d = a[1]; t = a[2] }
			n = split(t, f, ":"); s = 0
			for (i = 1; i <= n; i++) s = s * 60 + f[i]
			printf "%.2f\n", d * 86400 + s
		}'
}

HEADER="secs,own_kb,tree_kb,processes,files,threads,cpu_secs"

# One CSV row for a process and its tree, `secs` into the run. Empty when
# the process is gone.
sample() {
	local root=$1 secs=$2 pids own all=0 kb p n=0
	own=$(mem_kb "$root")
	[ -n "$own" ] || return 0
	pids=$(tree "$root")
	for p in $pids; do
		kb=$(mem_kb "$p")
		all=$((all + ${kb:-0}))
		n=$((n + 1))
	done
	echo "$secs,$own,$all,$n,$(fds_of "$root"),$(threads_of "$root"),$(cpu_secs "$root")"
}

# Prints the Markdown summary of a samples.csv and says whether kennel
# stayed steady: 0 steady, 1 grew, 2 too few samples to tell.
analyze() {
	local csv=$1 title=$2
	awk -F, -v grow="$grow" -v floor="$floor" -v title="$title" -v memory="$memory_name" '
		function median(arr, from, to,    k, i, j, x, v) {
			k = 0
			for (i = from; i <= to; i++) v[++k] = arr[i] + 0
			for (i = 2; i <= k; i++) {
				x = v[i]; j = i - 1
				while (j > 0 && v[j] > x) { v[j + 1] = v[j]; j-- }
				v[j + 1] = x
			}
			return (k % 2) ? v[(k + 1) / 2] : (v[k / 2] + v[k / 2 + 1]) / 2
		}
		function most(arr, from, to,    i, m) {
			m = arr[from] + 0
			for (i = from; i <= to; i++) if (arr[i] + 0 > m) m = arr[i] + 0
			return m
		}
		function share(from, to) {
			if (t[to] <= t[from]) return "-"
			return sprintf("%.1f%%", (cpu[to] - cpu[from]) / (t[to] - t[from]) * 100)
		}
		function size(kb) { return sprintf("%.0f MB", kb / 1024) }
		function span(s) {
			if (s < 120) return sprintf("%d s", s)
			if (s < 7200) return sprintf("%d min", s / 60)
			return sprintf("%.1f h", s / 3600)
		}
		function change(a, b) { return (a > 0) ? sprintf("%+.1f%%", (b - a) / a * 100) : "-" }
		NR == 1 { next }
		$2 != "" {
			n++; t[n] = $1; own[n] = $2; all[n] = $3; fds[n] = $5; thr[n] = $6; cpu[n] = $7
		}
		END {
			if (n < 4) {
				print "soak.sh: " n " samples are too few to tell, run it longer" > "/dev/stderr"
				exit 2
			}
			# The halves; the middle sample of an odd count goes in neither.
			h = int(n / 2); a1 = 1; b1 = h; a2 = n - h + 1; b2 = n
			m1 = median(own, a1, b1); m2 = median(own, a2, b2)
			w1 = median(all, a1, b1); w2 = median(all, a2, b2)
			f1 = most(fds, a1, b1); f2 = most(fds, a2, b2)
			r1 = most(thr, a1, b1); r2 = most(thr, a2, b2)
			limit = m1 * grow / 100
			if (limit < floor * 1024) limit = floor * 1024
			files_limit = f1 / 10
			if (files_limit < 8) files_limit = 8
			print "**" title "**"
			print ""
			print "| | first half | second half | change |"
			print "|---|---|---|---|"
			print "| kennel alone, median memory | " size(m1) " | " size(m2) " | " change(m1, m2) " |"
			print "| kennel and its tabs, median memory | " size(w1) " | " size(w2) " | " change(w1, w2) " |"
			print "| kennel open files, most | " f1 " | " f2 " | " sprintf("%+d", f2 - f1) " |"
			print "| kennel threads, most | " r1 " | " r2 " | " sprintf("%+d", r2 - r1) " |"
			print "| kennel CPU, share of one core | " share(a1, b1) " | " share(a2, b2) " | |"
			print ""
			print "Memory is the " memory ". " n " samples over " span(t[n] - t[1]) "."
			bad = ""
			if (m2 - m1 > limit) bad = bad " kennel memory grew by " size(m2 - m1) "."
			if (f2 - f1 > files_limit) bad = bad " Open files climbed by " (f2 - f1) "."
			if (r2 - r1 > 4) bad = bad " Threads climbed by " (r2 - r1) "."
			print ""
			if (bad != "") {
				print "Grew:" bad
				exit 1
			}
			print "Steady: kennel memory moved " size(m2 - m1) ", within " grow "% or " floor " MB."
		}' "$csv"
}

# kennel's memory over the run, alone and with its tabs, as an SVG anyone
# can open in a browser.
chart() {
	awk -F, -v memory="$memory_name" '
		NR == 1 { next }
		$2 != "" { n++; t[n] = $1; own[n] = $2 / 1024; all[n] = $3 / 1024; if (all[n] > top) top = all[n] }
		function line(arr, color,    i, s) {
			s = ""
			for (i = 1; i <= n; i++)
				s = s sprintf("%.1f,%.1f ", 60 + (t[i] - t[1]) / span * 720, 260 - arr[i] / top * 220)
			printf "<polyline fill=\"none\" stroke=\"%s\" stroke-width=\"2\" points=\"%s\"/>\n", color, s
		}
		END {
			if (n < 2) exit
			span = t[n] - t[1]; if (span <= 0) span = 1
			if (top <= 0) top = 1
			print "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"800\" height=\"300\" font-family=\"sans-serif\" font-size=\"12\">"
			print "<rect width=\"800\" height=\"300\" fill=\"#ffffff\"/>"
			print "<line x1=\"60\" y1=\"260\" x2=\"780\" y2=\"260\" stroke=\"#999999\"/>"
			print "<line x1=\"60\" y1=\"40\" x2=\"60\" y2=\"260\" stroke=\"#999999\"/>"
			printf "<text x=\"56\" y=\"44\" text-anchor=\"end\">%.0f MB</text>\n", top
			print "<text x=\"56\" y=\"264\" text-anchor=\"end\">0</text>"
			printf "<text x=\"780\" y=\"280\" text-anchor=\"end\">%.1f h</text>\n", span / 3600
			print "<text x=\"60\" y=\"280\">0 h</text>"
			printf "<text x=\"60\" y=\"24\">kennel memory (%s): alone in blue, with its tabs in gray</text>\n", memory
			line(all, "#888888")
			line(own, "#2563eb")
			print "</svg>"
		}' "$1"
}

stop() {
	local root=$1 rest p
	kill -0 "$root" 2>/dev/null || return 0
	rest=$(tree "$root")
	kill -TERM "$root" 2>/dev/null || true
	for _ in $(seq 50); do kill -0 "$root" 2>/dev/null || break; sleep 0.1; done
	kill -KILL "$root" 2>/dev/null || true
	# Tabs get SIGHUP as their terminal closes; anything that ignores it goes now.
	for p in $rest; do
		[ "$p" = "$root" ] || kill -TERM "$p" 2>/dev/null || true
	done
	wait "$root" 2>/dev/null || true
}

# Samples `root` every `every` seconds for `total` seconds into $out, with a
# line on stderr each time. Returns 1 when the process went away first.
watch() {
	local root=$1 total=$2 t0 now row
	t0=$(date +%s)
	echo "$HEADER" >"$out/samples.csv"
	while :; do
		now=$(date +%s)
		row=$(sample "$root" $((now - t0)))
		if [ -z "$row" ]; then
			echo "soak.sh: process $root went away $((now - t0)) s into the run" >&2
			return 1
		fi
		echo "$row" >>"$out/samples.csv"
		echo "$row" | awk -F, '{ printf "%6.1f min  kennel %.0f MB, with tabs %.0f MB in %d processes, %d files, %d threads\n", $1 / 60, $2 / 1024, $3 / 1024, $4, $5, $6 }' >&2
		[ $((now - t0)) -lt "$total" ] || return 0
		sleep "$every"
	done
}

finish() {
	local title=$1 verdict=0
	analyze "$out/samples.csv" "$title" >"$out/summary.md" || verdict=$?
	chart "$out/samples.csv" >"$out/memory.svg"
	echo
	cat "$out/summary.md"
	echo
	echo "samples: $out/samples.csv" >&2
	echo "summary: $out/summary.md" >&2
	echo "chart:   $out/memory.svg" >&2
	return "$verdict"
}

total_secs() { awk -v h="$hours" 'BEGIN { printf "%d\n", h * 3600 }'; }

# A path that goes in the state files as it is: no quote or backslash, which
# JSON or the agent's command line would read as something else. A space is
# fine, since the command quotes the path.
json_string_ok() {
	case $1 in *'"'* | *"'"* | *'\'*) echo "soak.sh: $1 has a quote or backslash, run it from a plainer folder" >&2; return 1 ;; esac
}

# The state folder kennel runs from: one agent, "soak", that new tabs run,
# and one tab to start with. The rest open from the command line, since
# restored tabs sleep until you open them.
write_state() {
	local dir=$1
	mkdir -p "$dir/state" "$dir/home/.claude" "$dir/home/.codex"
	for i in $(seq "$tabs"); do mkdir -p "$dir/work/$i"; done
	json_string_ok "$agent"
	json_string_ok "$dir"
	# kennel splits the command on spaces like a shell, so the path is in
	# single quotes for a checkout whose path has a space (agents::words).
	printf '{"agents":[{"name":"soak","command":"sh '\''%s'\''"}]}\n' "$agent" >"$dir/state/agents.json"
	printf '{"provider":"shell","agent":"soak","notify":false,"tray":false,"keep_awake":false,"pick_up":false,"sleep_idle":"never"}\n' \
		>"$dir/state/desktop.json"
	printf '{"version":1,"active":0,"tabs":[{"name":"soak 1","cwd":"%s","provider":"shell","session":null,"agent":"soak"}]}\n' \
		"$dir/work/1" >"$dir/state/tabs.json"
	# Stand-ins named claude and codex, first on kennel's PATH (on a Mac only
	# when kennel is given a terminal, see where it starts). A kennel that
	# could not read desktop.json opens claude tabs (prefs::load falls back
	# to its defaults); such a tab runs this instead of the real claude, and
	# the mark it leaves stops the run (see agents_ok).
	mkdir -p "$dir/bin"
	for name in claude codex; do
		printf '#!/bin/sh\necho "soak.sh: a tab started %s, not the stand-in agent" >&2\n: >"%s/started-%s"\nexit 1\n' \
			"$name" "$dir" "$name" >"$dir/bin/$name"
		chmod +x "$dir/bin/$name"
	done
}

# Whether the kennel run from DIR started only the stand-in agent: at least
# WANT tabs in its tabs.json, every one of them "soak", and no claude or
# codex started. Read after each tab opens, so a kennel that would run real
# agents is stopped before it opens the rest.
agents_ok() {
	local dir=$1 want=$2 tabs_in soak_in
	[ ! -e "$dir/started-claude" ] && [ ! -e "$dir/started-codex" ] || return 1
	tabs_in=$(grep -oE '"cwd": ?"' "$dir/state/tabs.json" | wc -l | tr -d ' ')
	soak_in=$(grep -oE '"agent": ?"soak"' "$dir/state/tabs.json" | wc -l | tr -d ' ')
	[ "$tabs_in" -ge "$want" ] && [ "$soak_in" = "$tabs_in" ]
}

# Waits up to 10 s for kennel to save tab WANT, then says whether every tab
# runs the stand-in.
wait_agents_ok() {
	local i
	for i in $(seq 20); do
		agents_ok "$tmp" "$1" && return 0
		[ ! -e "$tmp/started-claude" ] && [ ! -e "$tmp/started-codex" ] || return 1
		sleep 0.5
	done
	return 1
}

kennel_env() {
	env HOME="$tmp/home" CLAUDE_CONFIG_DIR="$tmp/home/.claude" CODEX_HOME="$tmp/home/.codex" \
		KENNEL_STATE_DIR="$tmp/state" PATH="$tmp/bin:$PATH" "$@"
}

# Seconds an `open` gets to ring kennel and return.
open_wait=10

# Opens tab I in the kennel at KPID. `kennel-desktop open` rings the
# kennel that runs and returns at once, but with that kennel gone it
# becomes a kennel itself, and with one that doesn't answer its doorbell it
# shows that kennel is already running: either way it would stay in the
# foreground and the run would wait on it for ever. So this fails when
# kennel has exited, and stops an open that hasn't returned in time.
open_tab() {
	local kpid=$1 i=$2 opener
	kill -0 "$kpid" 2>/dev/null || { echo "soak.sh: kennel in $tmp exited before tab $i opened" >&2; return 1; }
	kennel_env "$bin" open "$tmp/work/$i" --name "soak $i" >>"$out/kennel.log" 2>&1 &
	opener=$!
	for _ in $(seq $((open_wait * 10))); do
		kill -0 "$opener" 2>/dev/null || { wait "$opener"; return; }
		sleep 0.1
	done
	echo "soak.sh: opening tab $i did not return in $open_wait s, so kennel in $tmp is not answering" >&2
	stop "$opener"
	return 1
}

# A check of the script on this machine that opens no window and starts no
# kennel: the verdict on made-up runs, then the sampler on the stand-in
# agent itself, run for a few rounds.
self_test() {
	local csv rows ok=0 code
	# Not local: the trap runs after the function has returned.
	dir=$(mktemp -d "${TMPDIR:-/tmp}/kennel-soak-test.XXXXXX")
	root=
	trap 'stop "$root"; rm -rf "$dir"' EXIT
	expect() { # name wanted-code csv
		code=0
		analyze "$3" "self-test: $1" >/dev/null 2>&1 || code=$?
		if [ "$code" = "$2" ]; then
			echo "ok    $1"
		else
			echo "FAIL  $1: exit $code, wanted $2" >&2
			ok=1
		fi
	}
	csv=$dir/flat.csv
	{ echo "$HEADER"; for i in $(seq 0 59); do echo "$((i * 60)),$((92000 + (i % 3) * 300)),900000,31,54,23,$i"; done; } >"$csv"
	expect "a flat run is steady" 0 "$csv"
	csv=$dir/grows.csv
	{ echo "$HEADER"; for i in $(seq 0 59); do echo "$((i * 60)),$((92000 + i * 1500)),900000,31,54,23,$i"; done; } >"$csv"
	expect "memory that climbs fails the run" 1 "$csv"
	csv=$dir/small.csv
	{ echo "$HEADER"; for i in $(seq 0 59); do echo "$((i * 60)),$((92000 + i * 100)),900000,31,54,23,$i"; done; } >"$csv"
	expect "a few MB of drift never fails it" 0 "$csv"
	csv=$dir/files.csv
	{ echo "$HEADER"; for i in $(seq 0 59); do echo "$((i * 60)),92000,900000,31,$((54 + i)),23,$i"; done; } >"$csv"
	expect "open files that climb fail the run" 1 "$csv"
	csv=$dir/threads.csv
	{ echo "$HEADER"; for i in $(seq 0 59); do echo "$((i * 60)),92000,900000,31,54,$((23 + i / 4)),$i"; done; } >"$csv"
	expect "threads that climb fail the run" 1 "$csv"
	csv=$dir/short.csv
	{ echo "$HEADER"; echo "0,92000,900000,31,54,23,0"; echo "60,92000,900000,31,54,23,1"; } >"$csv"
	expect "two samples are too few to tell" 2 "$csv"

	# The agent's command as written, split the way a shell and kennel
	# split it, from a checkout whose path has a space.
	if (
		agent="$dir/a b/soak-agent.sh" tabs=1
		write_state "$dir/a b" &&
			eval "set -- $(sed -n 's/.*"command":"\([^"]*\)".*/\1/p' "$dir/a b/state/agents.json")" &&
			[ "$#" = 2 ] && [ "$2" = "$agent" ]
	); then
		echo "ok    a checkout path with a space stays one word in the agent's command"
	else
		echo "FAIL  the agent's command splits a path with a space:" >&2
		cat "$dir/a b/state/agents.json" >&2
		ok=1
	fi

	# The guard against real agents: the tabs.json written for the run
	# passes, one with a claude tab in it or a stand-in claude that ran
	# does not.
	local g="$dir/guard"
	if (
		agent="$dir/soak-agent.sh" tabs=1
		write_state "$g" && agents_ok "$g" 1 && ! agents_ok "$g" 2 &&
			printf '{"version":1,"tabs":[\n  {\n    "cwd": "/a",\n    "agent": "soak"\n  },\n  {\n    "cwd": "/b",\n    "provider": "claude"\n  }\n]}\n' \
				>"$g/state/tabs.json" &&
			! agents_ok "$g" 2 &&
			write_state "$g" && ! "$g/bin/claude" 2>/dev/null &&
			[ -e "$g/started-claude" ] && ! agents_ok "$g" 1
	); then
		echo "ok    a tab that would run claude or codex stops the run"
	else
		echo "FAIL  the guard against real agents let one through" >&2
		ok=1
	fi

	# Opening a tab, with stand-ins for kennel-desktop: one that rings and
	# returns passes, one that stays in the foreground as a kennel of its
	# own is stopped, and a kennel that exited fails before any open.
	if (
		tmp="$dir/opens" out="$dir/opens" open_wait=1 bin="$dir/opens/kennel-desktop"
		mkdir -p "$out"
		sleep 30 &
		alive=$!
		printf '#!/bin/sh\nexit 0\n' >"$bin"
		chmod +x "$bin"
		open_tab "$alive" 2 2>/dev/null || exit 1
		printf '#!/bin/sh\nexec sleep 30\n' >"$bin"
		! open_tab "$alive" 3 2>/dev/null || exit 1
		kill "$alive"
		wait "$alive" 2>/dev/null
		printf '#!/bin/sh\n: >"%s/ran"\n' "$tmp" >"$bin"
		! open_tab "$alive" 4 2>/dev/null && [ ! -e "$tmp/ran" ]
	); then
		echo "ok    an open that doesn't return, or a kennel that exited, stops the run"
	else
		echo "FAIL  opening a tab waits on a kennel that isn't answering" >&2
		ok=1
	fi

	mkdir -p "$dir/work"
	(cd "$dir/work" && SOAK_PACE=1 SOAK_LINES=20 exec sh "$agent" >/dev/null 2>&1) &
	root=$!
	sleep 2
	out=$dir/out
	mkdir -p "$out"
	every=1
	if watch "$root" 5 2>/dev/null; then
		echo "ok    the stand-in agent was sampled every second"
	else
		echo "FAIL  the stand-in agent went away while it was sampled" >&2
		ok=1
	fi
	rows=$(awk -F, 'NR > 1 && $2 > 0 && $4 >= 1 && $6 >= 1 && $7 != ""' "$out/samples.csv" | wc -l | tr -d ' ')
	if [ "$rows" -ge 4 ]; then
		echo "ok    $rows samples read memory, processes, threads and CPU ($memory_name on $system_name)"
	else
		echo "FAIL  only $rows good samples in $out/samples.csv:" >&2
		cat "$out/samples.csv" >&2
		ok=1
	fi
	if finish "self-test on $system_name" >/dev/null 2>&1; then
		echo "ok    the stand-in's own memory reads as steady"
	else
		echo "FAIL  the stand-in's run did not read as steady:" >&2
		cat "$out/summary.md" >&2
		ok=1
	fi
	if grep -q '<polyline' "$out/memory.svg"; then
		echo "ok    the chart has its lines"
	else
		echo "FAIL  the chart is empty" >&2
		ok=1
	fi
	if [ -s "$dir/work/soak-agent.txt" ]; then
		echo "ok    the stand-in wrote its file for undo to copy"
	else
		echo "FAIL  the stand-in wrote no file" >&2
		ok=1
	fi
	return "$ok"
}

if [ "$mode" = test ]; then
	needs
	self_test
	exit $?
fi

needs
secs=$(total_secs)
title="kennel soak on $system_name: $tabs tabs for $hours h, a sample every $every s"
if [ -z "$out" ]; then
	out=$(mktemp -d "${TMPDIR:-/tmp}/kennel-soak.XXXXXX")
fi
mkdir -p "$out"

if [ -n "$pid" ]; then
	if [ "$mode" = dry ]; then
		echo "would watch process $pid and everything under it for $hours h, a sample every $every s, into $out"
		sample "$pid" 0 | sed 's/^/a sample now: /'
		exit 0
	fi
	kill -0 "$pid" 2>/dev/null || { echo "soak.sh: no process $pid" >&2; exit 1; }
	title="kennel soak on $system_name: process $pid for $hours h, a sample every $every s"
	watch "$pid" "$secs" || exit 1
	finish "$title"
	exit $?
fi

bin=${bin:-$(command -v kennel-desktop || true)}
if [ "$mode" != dry ] && { [ -z "$bin" ] || [ ! -x "$bin" ]; }; then
	echo "soak.sh: no kennel-desktop on PATH, pass --bin" >&2
	exit 1
fi
if [ "$system" = Linux ] && [ "$mode" != dry ] && [ -z "${WAYLAND_DISPLAY:-}" ] && [ -z "${DISPLAY:-}" ]; then
	echo "soak.sh: no display (WAYLAND_DISPLAY or DISPLAY); a headless compositor will do" >&2
	exit 1
fi

# Short, so kennel's socket path in it stays under the system's limit.
tmp=$(mktemp -d "${TMPDIR:-/tmp}/ks.XXXXXX")
kpid=
cleanup() {
	[ -z "$kpid" ] || stop "$kpid"
	rm -rf "$tmp"
}
trap cleanup EXIT
write_state "$tmp"

if [ "$mode" = dry ]; then
	echo "would run: ${bin:-kennel-desktop} $tmp/work/1"
	echo "  with HOME=$tmp/home CLAUDE_CONFIG_DIR=$tmp/home/.claude CODEX_HOME=$tmp/home/.codex KENNEL_STATE_DIR=$tmp/state"
	echo "then open $((tabs - 1)) more tabs: kennel-desktop open $tmp/work/N --name \"soak N\""
	echo "then sample it every $every s for $hours h ($secs s) into $out, measuring the $memory_name"
	for f in agents.json desktop.json tabs.json; do
		echo "--- $f"
		cat "$tmp/state/$f"
	done
	echo "--- a sample of a sleep started for it, to show the sampler works here"
	sleep 30 &
	echo "$HEADER"
	sample $! 0
	kill $! 2>/dev/null || true
	wait $! 2>/dev/null || true
	rmdir "$out" 2>/dev/null || true
	exit 0
fi

echo "kennel: starting with $tabs tabs running the stand-in agent..." >&2
# A command put in the background gets /dev/null for its input, and a kennel
# on a Mac whose input is not a terminal takes the login shell's PATH
# (platform/macos/env.rs), where the system's folders come before the
# stand-ins. So kennel gets this terminal when there is one; without one, a
# claude on the system's PATH could start, and only the tabs.json check
# below stands in its way.
if [ -t 0 ]; then
	kennel_env "$bin" "$tmp/work/1" >"$out/kennel.log" 2>&1 </dev/tty &
else
	[ "$(uname -s)" != Darwin ] ||
		echo "soak.sh: not run from a terminal, so on a Mac the stand-in claude and codex may not come first on kennel's PATH" >&2
	kennel_env "$bin" "$tmp/work/1" >"$out/kennel.log" 2>&1 &
fi
kpid=$!
sleep 3
# The tabs.json read here is still the one write_state wrote, until kennel
# saves its own, so this only catches a stand-in claude or codex that ran.
# The checks after each open below need tabs kennel saved itself.
wait_agents_ok 1 || { echo "soak.sh: kennel in $tmp started a real agent; stopping it" >&2; exit 1; }
for i in $(seq 2 "$tabs"); do
	open_tab "$kpid" "$i" || { echo "soak.sh: see $out/kennel.log" >&2; exit 1; }
	if ! wait_agents_ok "$i"; then
		echo "soak.sh: tab $i of kennel in $tmp does not run the stand-in agent; stopping kennel" >&2
		cat "$tmp/state/tabs.json" >&2 || true
		exit 1
	fi
done
echo "kennel: $tabs tabs open. Put another window in front of kennel's now and leave it there." >&2
# The first minutes are kennel filling its caches; the halves start after.
sleep 30
watch "$kpid" "$secs" || exit 1
finish "$title"
