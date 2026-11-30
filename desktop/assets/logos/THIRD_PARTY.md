## Agent logos

kennel shows these logos beside the tabs that run each agent, to say which
program a tab runs. Each is its owner's trademark, and its use here implies no
endorsement. The files are changed only this far: cropped to a square and
centred, title, metadata and size attributes removed, a background tile
dropped where noted, and in a `-color` file the parts kennel tints (written
`currentColor`) noted below. The one-color file of the same name is the same
shape with its fills removed. In a theme where a brand color would not stand
off the background by 3:1, kennel draws it a shade lighter or darker, its
hue kept (`desktop/src/ui/logos.rs`).

| file | logo of | source | license |
|---|---|---|---|
| claude | Claude | lobehub/lobe-icons `claude-color.svg` | MIT |
| codex | Codex | lobehub/lobe-icons `codex-color.svg` (white tile dropped), `codex.svg` | MIT |
| opencode | opencode | lobehub/lobe-icons `opencode.svg` | MIT |
| gemini | Gemini | lobehub/lobe-icons `gemini-color.svg` | MIT |
| aider | aider | Aider-AI/aider `aider/website/assets/icons/safari-pinned-tab.svg`, the "a" cut out of its square, in `#14b014` from `aider/website/assets/logo.svg` | Apache-2.0 |
| cursor | Cursor | lobehub/lobe-icons `cursor.svg` | MIT |
| copilot | GitHub Copilot | lobehub/lobe-icons `githubcopilot.svg` | MIT |
| grok | Grok | lobehub/lobe-icons `grok.svg` | MIT |
| antigravity | Google Antigravity | lobehub/lobe-icons `antigravity-color.svg`, its shape kept and its blurred color fields drawn as two gradients, which look the same at 14 px and draw in a fraction of the time | MIT |
| amp | Amp | lobehub/lobe-icons `amp-color.svg`, `amp.svg` | MIT |
| factory | Factory (droid) | Factory-AI/factory `docs/favicon.svg` (white tile dropped) | no license stated; used to name the agent |
| kimi | Kimi | lobehub/lobe-icons `kimi-color.svg`, `kimi.svg` | MIT |
| kilo | Kilo Code | lobehub/lobe-icons `kilocode.svg` | MIT |
| crush | Charm (crush) | traced from charmbracelet/crush `internal/ui/notification/crush-icon-solo.png`, on its pixel grid | FSL-1.1-MIT |
| qwen | Qwen | lobehub/lobe-icons `qwen-color.svg` | MIT |
| pi | pi | simple-icons/simple-icons 16.39.0 `icons/pi.svg` | CC0-1.0 |
| omp | oh-my-pi | can1357/oh-my-pi `assets/icon.svg` (its white bars as `currentColor`) | MIT |
| devin | Devin | lobehub/lobe-icons `devin-color.svg`, `devin.svg` | MIT |
| hermes | Hermes Agent | lobehub/lobe-icons `hermesagent.svg` | MIT |
| goose | goose | lobehub/lobe-icons `goose.svg` | MIT |
| cline | Cline | lobehub/lobe-icons `cline.svg` | MIT |
| openhands | OpenHands | lobehub/lobe-icons `openhands-color.svg` (its black outline as `currentColor`), `openhands.svg` | MIT |
| kiro | Kiro | lobehub/lobe-icons `kiro-color.svg`, `kiro.svg` | MIT |
| codewhale | Codewhale | codewhale-hq/Codewhale `brand/mark-mono.svg` | MIT |
| openclaude | OpenClaude | Twigpine/openclaude `web/public/openclaude-logo.svg` (black tile and shadow dropped) | no license stated; used to name the agent |
| qoder | Qoder | lobehub/lobe-icons `qoder-color.svg` | MIT |
| mistral | Mistral AI (vibe) | lobehub/lobe-icons `mistral-color.svg` (`gold` written as `#FFD700`) | MIT |
| commandcode | Command Code | lobehub/lobe-icons `commandcode.svg` | MIT |
| atlassian | Atlassian (rovodev) | simple-icons/simple-icons 16.39.0 `icons/atlassian.svg` | CC0-1.0 |

lobehub/lobe-icons files are from commit
`5034719d101444e1e5931831bdc1a858c9111f8a`, under `packages/static-svg/icons/`:

    MIT License

    Copyright (c) 2023 LobeHub

    Permission is hereby granted, free of charge, to any person obtaining a copy
    of this software and associated documentation files (the "Software"), to deal
    in the Software without restriction, including without limitation the rights
    to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
    copies of the Software, and to permit persons to whom the Software is
    furnished to do so, subject to the following conditions:

    The above copyright notice and this permission notice shall be included in all
    copies or substantial portions of the Software.

    THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
    IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
    FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
    AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
    LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
    OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
    SOFTWARE.

The other repositories' files are from these commits, under their own
licenses. The MIT text is as above. The Apache-2.0 text, for aider's, and
the FSL-1.1-MIT text, for crush's (also in `FSL-1.1-MIT.txt` here), are in
THIRD_PARTY_NOTICES.txt:

- Aider-AI/aider `5dc9490bb35f9729ef2c95d00a19ccd30c26339c`, Apache-2.0
- can1357/oh-my-pi `112c5ec5bed904b75ec998adc3effba0e9fb2847`, MIT
- codewhale-hq/Codewhale `f68db29b6981a3eb91721747924343062f26c5dc`, MIT
- Twigpine/openclaude `3ba752edb36dde51fb526a37a424d57171b1688f`
- Factory-AI/factory `ddd7d36e2577929ad1a2c1dc5b9ee04580325c3b`
- charmbracelet/crush `11e29ce16c40355ea9a9c5e1e5ac05218b97d2b1`, FSL-1.1-MIT

The site (`site/components/ui/marks.tsx`, `site/app/_og/card.tsx`) draws
the claude and codex logos from here.
