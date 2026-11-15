#!/bin/sh
# A stand-in for a coding agent, for scripts/soak.sh. It never runs a real
# agent and reads nothing: it loops, printing what claude and codex print
# while they work, so kennel can be watched for hours under the same kind of
# load without a plan's limit going into it.
#
# Each round it:
#   - says it is working, the way claude does (OSC 7501 state=working),
#   - spins a status line inside synchronized updates (mode 2026),
#   - prints a long answer: colors, wide characters, emoji, a hyperlink
#     (OSC 8) and a line long enough to wrap,
#   - every fifth round clears the screen (CSI 2 J) and paints it again, as
#     claude does when it redraws, and every fiftieth clears the scrollback
#     too (CSI 3 J). A round prints over 120 lines, so the scrollback (2000
#     lines, src/term.rs) fills after about 16 rounds and stays full for
#     most of the run,
#   - writes one small file in the folder it runs in, so undo has a change
#     to keep a copy of,
#   - says it is idle, then waits.
#
#   scripts/soak-agent.sh [ROUNDS]    # forever without ROUNDS
#
# SOAK_PACE is the wait between rounds in seconds (default 20), and
# SOAK_LINES how long each answer is (default 120).
set -eu

rounds=${1:-0}
pace=${SOAK_PACE:-20}
lines=${SOAK_LINES:-120}
esc=$(printf '\033')
bel=$(printf '\007')

report() {
	printf '%s]7501;state=%s:app=soak-agent%s' "$esc" "$1" "$bel"
}

spin() {
	n=0
	for frame in '|' '/' '-' '\' '|' '/' '-' '\' '|' '/' '-' '\'; do
		n=$((n + 1))
		printf '%s[?2026h\r%s Thinking... (%d) %s[2m(esc to interrupt)%s[0m%s[K%s[?2026l' \
			"$esc" "$frame" "$n" "$esc" "$esc" "$esc" "$esc"
		sleep 0.1
	done
	printf '\r%s[K' "$esc"
}

answer() {
	i=1
	while [ "$i" -le "$lines" ]; do
		case $((i % 8)) in
		0) printf '%s[1;32m+%s[0m added line %d to src/lib.rs\n' "$esc" "$esc" "$i" ;;
		1) printf '%s[31m-%s[0m removed line %d from src/lib.rs\n' "$esc" "$esc" "$i" ;;
		2) printf '  日本語の行 %d, 全角の文字は二つの桁を使う\n' "$i" ;;
		3) printf '  emoji 🐶 🦀 ✅ on line %d\n' "$i" ;;
		4) printf '  see %s]8;;https://example.com/soak/%d%s\\the docs%s]8;;%s\\ for line %d\n' \
			"$esc" "$i" "$esc" "$esc" "$esc" "$i" ;;
		5) printf '  %s\n' "a line long enough to wrap in any tab: $(printf '%0160d' 0 | tr 0 x)" ;;
		6) printf '%s[38;5;%dm  256 colors, %d%s[0m\n' "$esc" "$((i % 256))" "$i" "$esc" ;;
		*) printf '  plain text, line %d of %d\n' "$i" "$lines" ;;
		esac
		i=$((i + 1))
	done
}

repaint() {
	printf '%s[H%s[2J' "$esc" "$esc"
	if [ $((round % 50)) -eq 0 ]; then
		printf '%s[3J' "$esc"
	fi
	i=1
	while [ "$i" -le 40 ]; do
		printf '%s[2m%3d%s[0m  redrawn line %d\n' "$esc" "$i" "$esc" "$i"
		i=$((i + 1))
	done
}

round=0
while [ "$rounds" -eq 0 ] || [ "$round" -lt "$rounds" ]; do
	round=$((round + 1))
	report working
	spin
	if [ $((round % 5)) -eq 0 ]; then
		repaint
	fi
	answer
	printf 'round %d\n' "$round" >soak-agent.txt 2>/dev/null || true
	printf '%s[1m> %s[0mround %d done\n' "$esc" "$esc" "$round"
	report idle
	if [ "$rounds" -eq 0 ] || [ "$round" -lt "$rounds" ]; then
		sleep "$pace"
	fi
done
