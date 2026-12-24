# AkashOS

An experimental OS where the UI is generated on demand by AI agents. Written in Rust.

The operating systems we use were designed when a person had to work every
application by hand. AkashOS asks what the interface looks like when it is made for
you, at the moment something matters, and then goes away.

There is no home screen, no grid of apps and no folders to dig through. There is you,
your agent, and a surface. Ask what needs you today and a small, clear view forms
with just those things. Open anything to go deeper. Pin what you want to keep, and
let the rest dissolve.

The name comes from *Akasha*, the Sanskrit word for the ether, the field everything
emerges from.

## Where it is today

**Early, and being built in the open.** You can start it, ask for things, open them, go
deeper and pin what you want to keep. Some kinds of card are still being designed, and
the first request and the first pin can make the picture hesitate for a moment.

| Phase | What it means | State |
| --- | --- | --- |
| 1. Docker | Start AkashOS with one command on an ordinary computer | Works, still being polished |
| 2. Virtual machine | The same AkashOS on its own small Linux system | In progress. It starts, answers and pins, but it is slow without hardware support |
| 3. Real hardware | AkashOS starts when the computer does | Not started, on purpose |

## Start it

1. Install [Docker Desktop](https://www.docker.com/products/docker-desktop/), a free
   program that keeps AkashOS apart from the rest of your computer. Open it and wait
   until it says it is running.
2. On this page, choose **Code**, then **Download ZIP**, and unpack it.
3. **Windows:** double-click `akash.cmd`. **Mac or Linux:** open a terminal in the
   folder and type `./akash`.

The first start builds AkashOS on your computer. That took seven and a half minutes when we
tried it on a fast one. Later starts take less than five seconds. AkashOS opens in its own
window. Just start typing, or press **Ctrl+Space**, and ask *What needs a reply?* On a Mac,
typing is the sure way: macOS keeps Cmd+Space for its own search.

To stop it, type `akash.cmd stop` or `./akash stop` in that folder. Everything you
pinned is there the next time.

*What has been tried:* `akash.cmd` on Windows 11 and `./akash` on Linux, with Docker on a
virtual Linux computer. A pinned view came back unchanged after the container was deleted
and made again. Docker Desktop itself, and `./akash` on a Mac, have not been tried yet.

## How it stays trustworthy

- **The agent points at things. It does not retype them.** It chooses which cards to
  show and which of your items go in them. Every email, number and date on a card is
  then read from your own data. If a model writes a sentence beside the cards, its
  numbers and dates are checked against those items too. The rest of that sentence is
  the model's own words and can be wrong, so AkashOS always shows who wrote it.
- **You know what an AI sees.** Connect one, and it gets your question plus names, titles
  and short extracts from the items that match, 48 at most. It never gets email addresses
  or items that don't match. If nothing matches, nothing is sent. With no AI connected,
  nothing leaves your computer.
- **Every generated view is checked before it is drawn.** If something is wrong with
  it, you get a calm message and never a broken screen.
- **It works without an AI account.** AkashOS includes an invented sample life, and it
  says plainly when no model was involved.

## Look inside

- [How it is put together](docs/ARCHITECTURE.md)
- [The sample world](docs/SAMPLE_WORLD.md)
- [The design conversation](design/DIALOGUE.md)

## License

AkashOS is under the [MIT License](LICENSE). Fonts, the embedding model and other
[third-party material](docs/THIRD_PARTY.md) keep their own licenses.
