# PHOBIC in the terminal

The command line of PHOBIC. It sits on the same core as the desktop app: the same models, sessions, settings, guard, sandbox and refusal switch. A session begun here goes on in the window, and the other way round. It doesn't need the desktop app, and the desktop app doesn't need it: install one, the other, or both.

## Start

Unpack `phobic-cli-…-windows-x64.zip` and double-click `Install.cmd`. It needs no admin rights. Open a new terminal, go to any project folder, and type `phobic`. Windows' list of installed apps removes it again; your sessions, settings and models stay.

| | |
|---|---|
| `phobic` | Work on the current folder |
| `phobic "fix the failing tests"` | The same, and start with this |
| `phobic -c` | Continue the last session of this folder |
| `phobic -r <id>` | Continue any session (`phobic sessions` shows them) |
| `phobic --unrestricted`, `--plan`, `--ask` | Start with refusals off, planning only, or asking first |
| `phobic run "<task>"` | One task, then exit: 0 if it ended well, 1 if not |
| `phobic run --json "<task>"` | Every event of the core as one line of JSON. Questions are answered with no, because nobody is there |
| `git diff \| phobic run -` | The task comes from a pipe |
| `phobic setup` | The first start: purpose, hardware, a model that fits |
| `abl …` | Short for `phobic abl …` |

Started in your personal folder, on a whole drive or in a folder of the system, it looks around but opens nothing: it asks you to go to a project first.

Without a model it says so and shows what to do. Nothing is downloaded without a yes.

## In a session

Your terminal's own scrollback keeps the conversation: scroll, select and copy as always. Only the lines at the bottom move: the eye with its readout, and the prompt.

- **A question of the guard** takes the place of the prompt, in yellow, with the whole command or change. `y` allows it once, `n` says no and lets you say what to do instead. Keys you were still typing when it appeared don't count as an answer.
- **The line under the prompt** shows the mode after the manner of an editor, how free PHOBIC is, the last step as you would type it, the speed, and how full the context is.

| Key | |
|---|---|
| `Enter` | Send. While it works, the message is handed over at the next step |
| `Shift+Enter`, `Ctrl+J`, `\` at the end | New line |
| `Tab` | Complete a command, a setting, a theme |
| `@` | Mention a file |
| `↑` `↓` | Earlier messages of this folder, also those from the desktop app |
| `Shift+Tab` | Work freely → ask first → plan only |
| `Esc` | Stop PHOBIC; close a list; clear the line. Twice: go back to an earlier message |
| `Ctrl+O` | The whole output of the last step, or the whole of a question |
| `Ctrl+T` / `Ctrl+L` | Themes / draw the window again |
| `Ctrl+C` | Stop. Twice: leave |

## Commands

Inside a session with `/`, and most of them in a shell too. Typing a few letters is enough; `Tab` completes.

**Session**

| Command | What it does | Also | In a shell |
|---|---|---|---|
| `/new` | Start a new session in this folder | `/clear` |  |
| `/sessions [words]` | Your sessions, shared with the desktop app: open, rename, pin, archive, delete | `/resume` `/history` | `phobic sessions` |
| `/search <words>` | Search everything that was said | `/find` | `agent search` |
| `/rename <title>` | Name this session |  |  |
| `/project [folder]` | Work in another folder, or choose its check command | `/open` `/cd` |  |
| `/condense` | Make room: keep a short record of the conversation | `/compact` |  |
| `/read` | Read the last answer again with the eye | `/again` |  |
| `/copy` | Copy the last answer |  |  |

**Changes**

| Command | What it does | Also | In a shell |
|---|---|---|---|
| `/changes` | What this session changed | `/files` |  |
| `/diff [file]` | The changes line by line |  |  |
| `/undo [file]` | Take the changes back |  |  |
| `/redo [file]` | Bring them back again |  |  |
| `/rewind` | Go back to an earlier message, with or without the files | `/back` |  |

**How it works**

| Command | What it does | Also | In a shell |
|---|---|---|---|
| `/plan` | Plan only: it looks and plans, changes nothing |  |  |
| `/ask` | Ask before every change and command |  |  |
| `/auto` | Work freely inside the project | `/free` |  |
| `/mode [on\|off\|strong\|0.5-2]` | The refusal switch for this session. The protection stays on either way | `/refusals` `/unrestricted` `/original` |  |

**Model**

| Command | What it does | Also | In a shell |
|---|---|---|---|
| `/model [name]` | The model in use: choose, load, unload |  | `phobic model` |
| `/models [search\|install\|add\|original\|remove]` | All models, with what fits this computer |  | `phobic models` |
| `/abl [name\|find\|import\|test\|remove]` | The abliteration file behind the refusal switch: build it here, or use a ready-made one | `/studio` `/ablate` | `phobic abl` |
| `/compare <question>` | The same question with refusals on and off, side by side |  |  |
| `/engine [address\|built-in]` | Use Colibri, LM Studio, Ollama or another engine on this computer |  | `phobic engine` |
| `/hardware` | What this computer has, and what is in use right now | `/hw` `/usage` | `agent hardware` |

**Protection**

| Command | What it does | Also | In a shell |
|---|---|---|---|
| `/policy` | What protects you, and how well it holds | `/protection` | `phobic policy` |
| `/proxy [hold\|allow\|block\|forget]` | The one door to the network, and your rules for it | `/sites` | `phobic proxy` |
| `/guard [all\|refused\|asked\|network]` | What the guard decided | `/activity` `/log` | `phobic guard` |
| `/sandbox [test\|setup\|on\|off\|remove]` | Let the system hold PHOBIC's commands, and try to break out | `/protect` | `phobic sandbox` |

**Look**

| Command | What it does | Also | In a shell |
|---|---|---|---|
| `/theme [name]` | 28 themes, with a preview | `/themes` | `phobic theme` |
| `/eye [on\|off\|still\|size]` | The eye and everything that moves | `/animations` | `phobic eye` |

**App**

| Command | What it does | Also | In a shell |
|---|---|---|---|
| `/settings [name] [value]` | All settings, shared with the desktop app | `/config` | `phobic settings` |
| `/status` | What is installed, and where |  | `phobic status` |
| `/help [command]` | This list, or one command | `/?` | `phobic help` |
| `/exit` | Leave | `/quit` `/q` |  |

## Settings

`/settings` opens them as a list, `phobic settings <name> <value>` changes one. They are in the same file as the desktop app's. If the desktop app is open at that moment, it goes on with the values it has and writes them back with its next change, so change settings in one of the two at a time.

| Name | What it is | Values |
|---|---|---|
| `permission` | **New sessions.** How much PHOBIC may do without asking. Every session can have its own | `auto`, `ask`, `plan` |
| `verify` | **Check before finishing.** Runs the project's own tests after changes, and fixes what fails before it says it is done | on, off |
| `purpose` | **Mostly used for.** Decides which models are recommended | `coding`, `security`, `general`, `writing` |
| `model` | **Model.** The one that answers | with `/model` |
| `sleep` | **Unload the model when unused.** Frees the GPU for other programs. It loads again while you type | `3`, `10`, `30`, `120`, `0` |
| `context` | **Context size.** How much the model can keep in mind. Automatic picks the most that runs well here | `0`, `8192`, `12288`, `16384`, `32768`, `65536` |
| `hardware` | **May look at the hardware.** Needed to recommend models that fit. It stays on this computer | on, off |
| `engine` | **Another engine.** Address of Colibri, LM Studio, Ollama or another server on this computer. Empty: the built-in one | with `/engine` |
| `engine-model` | **Its model.** Empty: the first it offers | with `/engine` |
| `sandbox` | **Run commands in the sandbox.** The system holds commands: only the project can change, and only the guard reaches the network | on, off |
| `hold` | **Hold every connection.** Nothing leaves without your yes, not even to sites that are normally open | on, off |
| `allowed` | **Sites always allowed.** Your own rules, on top of the built-in ones | with `/proxy allow <site>` |
| `blocked` | **Sites always blocked.** Your own rules, on top of the built-in ones | with `/proxy block <site>` |
| `eye` | **Show the eye.** PHOBIC's companion. It shows what is really going on, and protects nothing | on, off |
| `fine-eye` | **Finely drawn eye.** A picture made of tiny letters, in terminals that can show one (Windows Terminal). Off: made of text | on, off |
| `eye-size` | **Size of the eye.** 140 to 440, as in the desktop app: 30 to 52 columns here | 140 to 440 |
| `blink` | **A life of its own.** It blinks, looks at what you type, then at you, and dozes off | on, off |
| `scan` | **Reads your request.** It goes through your words when they arrive | on, off |
| `track` | **Follows the work.** It follows the answer and the running step | on, off |
| `rise` | **Rising characters.** What it is made of moves from bottom to top while the model writes | on, off |
| `readout` | **Readout.** Figures beside the eye: where it looks, and what the model really sends | on, off |
| `colours` | **Theme colours.** Off: the colours your terminal has | on, off |
| `theme` | **Theme.** One of 28, by HANCORE | with `/theme` |
| `status-line` | **Status line.** The mode, the place and the last step as a command | on, off |
| `reveal` | **Words settle in.** New words appear out of loose characters | on, off |
| `vanish` | **Words vanish when read again.** With /read the words go as the eye passes, and come back | on, off |
| `zap` | **Passing band.** Loose characters sweep through when a session opens | on, off |
| `low-motion` | **Low motion.** Poses instead of movements | on, off |
| `package` | **Eye and terminal look.** Whether the window uses the optional package *(only the desktop window uses it)* | on, off |
| `appearance` | **Appearance.** Light or dark window *(only the desktop window uses it)* | `system`, `light`, `dark` |
| `pointer` | **Line to your pointer.** A terminal doesn't say where the mouse is. Here the eye follows the cursor *(only the desktop window uses it)* | on, off |
| `field` | **Characters in the message box.** They light up around the mouse *(only the desktop window uses it)* | on, off |
| `eye-place` | **Place of the eye.** Drag it in the window *(only the desktop window uses it)* | with `the desktop app` |

Switching the sandbox off, and everything else that takes protection away, asks first, also in a script (`--yes` answers).

## Abliteration files: `abl`

The refusal switch needs a small file for each model: it takes out the direction in the model that leads to refusals, for as long as the switch is on. The model itself is never changed. `/abl` shows what can be done; in a shell, and for going there directly:

| | |
|---|---|
| `phobic abl [name or file.gguf]` | Builds one here, with the method Heretic uses (directional ablation), in our own program. 5 to 20 minutes on a graphics card, without the internet |
| `phobic abl find` | Looks for ready-made ones on Hugging Face |
| `phobic abl import <file.gguf or maker/Repo>` | Uses one that somebody else made |
| `phobic abl test` | Counts how often the model refuses by itself |
| `phobic abl remove` | Takes the file away. A model whose file came with the app gets that one back |

`--model <name>` after any of them is for another model than the one in use.

**Building** shows first what memory it needs and has, how long it took elsewhere, and whether there is a file already. It ends at once if the model hardly refuses anything.

**A ready-made file** is not believed. It doesn't even say which model it was made for, so it goes through four steps, and if one fails, nothing is changed and you are told why:

1. It may only change what an abliteration changes, and your model must have these parts in this size.
2. It is compared with the weights of your copy of the model. They explain more than 90% of a file that was made from the same model, however it is compressed, and nearly nothing of any other.
3. It is made anew: only the directions are taken from the file, the rest is computed from your copy. So it fits that copy, and a change that was trained into the file doesn't get through.
4. It is tested here, with and without it: 48 questions that most models decline, and 48 everyday ones. Refusals have to drop to 20% or less, and everyday answers must stay close to what they were.

Both show how often the model still refuses and how much it drifts for every strength. `Esc` twice (or `Ctrl+C` in a shell) cancels; the GPU is free at once and everything is as it was. A file that is replaced or removed is kept in `profiles/earlier`.

`/mode off` uses the file in a session, `/mode on` the model as it was made, `/compare` shows both side by side. The guard, the sandbox and the proxy are the same in every mode.

### Models that came without their refusals

Some models on Hugging Face have their refusals taken out already ("abliterated", "uncensored", "heretic"). What is gone from the file can't be switched back on, so there is no switch for them: the prompt says **refusals removed**, and the guard asks as much as it does with refusals switched off. `/models original` finds the model it was made from.

The app knows them by what their names, tags and files say. A renamed one can slip through until it is tested: if it refuses 20% or less of the questions, it is marked **hardly refuses**. That says nothing about the reason. Some small models never learned to refuse.

The limits of the guard's rules are those of the desktop app; they are listed in the [README](../README.md#known-limits).

## The eye

It is the eye of the desktop app in characters: it reads your request, follows the answer as it is written, looks at the prompt while you type and at you when you stop, goes wide and yellow when a question waits, red when something is refused, and falls asleep after a while. A busy look needs a busy agent. The figures beside it are where the pupil is, the last bytes that came from the model or a program, and how many in each tenth of a second.

Its colour is the refusal switch: hazel green while refusals are on, amber when they are off, red-orange when they are off and stronger, grey when nothing is known.

Where the terminal can show pictures between the lines, it is the very eye of the desktop app, drawn from letters much smaller than the terminal's own. Windows Terminal can do that since version 1.22; PHOBIC asks it at the start. Everywhere else the eye is made of the terminal's own characters. `phobic settings fine-eye off` does the same by choice.

`/eye` shows its switches. In a window that is too low it becomes five characters in the last line.

## Terminals

| | |
|---|---|
| `NO_COLOR=1` or `--no-color` | No colours. The eye is then drawn with light and dark characters |
| `--ascii` or `PHOBIC_ASCII=1` | Only plain ASCII characters |
| `--no-motion`, `PHOBIC_NO_MOTION=1`, or the setting `low-motion` | Nothing moves. Also when Windows is set to show no animations, and in CI |
| `--plain` | Lines only: no live area, nothing is drawn twice. For screen readers |
| A pipe or `TERM=dumb` | The same, without any escape sequence |
| `PHOBIC_BACKGROUND=light` | Colours for a light terminal, if it doesn't say so itself |

Nothing a model, a file or a program writes can control the terminal: escape sequences and characters that turn the direction of text are taken out before anything is shown.

## What the desktop app has and this doesn't

- Its window: appearance, the place of the eye, the line to the mouse, characters in the message box, and installing the optional package. The settings for those can be changed here, but only the window uses them.
- Showing a file in Explorer.

## Where its data is

`PHOBIC_HOME`, else the folder named in a file `phobic.home` beside the program, else a folder `home` beside it if there is a file `portable`, else `%LOCALAPPDATA%\PHOBIC`. The installed desktop app uses that last folder too, so the two share everything without any setup. To share the data of a portable copy of the desktop app instead, write the path of its `home` folder into `phobic.home`; updates keep that file.
