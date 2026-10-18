# Security

kennel runs your agent CLIs in terminals on your own machine. It keeps its state in one folder
(`~/.local/state/kennel` on Linux, see [PRIVACY.md](PRIVACY.md) for the others), talks to its own
running copy over a socket in that folder (a named pipe on Windows), and sends desktop
notifications through the system. It does not read login tokens, does not write to `~/.claude`
or `~/.codex`, and its own code opens no network connections.

That limits the blast radius of most issues, but not all of them. If you find something that could
harm a user, for example a crafted session file or link that runs a command when kennel opens it,
please report it privately rather than opening a public issue.

Use GitHub's [private vulnerability reporting](https://docs.github.com/en/code-security/security-advisories/guidance-on-reporting-and-writing-information-about-vulnerabilities/privately-reporting-a-security-vulnerability)
on this repository. You should get a response within a week, and credit in the fix if you want it.

Please do not report findings from automated scanners without checking they are real and reachable
in kennel. Only the latest release is supported.
