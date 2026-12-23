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

**Early, and being built in the open.** The foundation is in place: the service, the
shared contract between agent and interface, and the boundary that lets the system
underneath be swapped later. The interface itself is still being made. This page will
gain a one-command start once that command has been run and checked.

| Phase | What it means | State |
| --- | --- | --- |
| 1. Docker | Start AkashOS with one command on an ordinary computer | In progress |
| 2. Virtual machine | The same AkashOS on its own small Linux system | In progress. It has started, with an early surface |
| 3. Real hardware | AkashOS starts when the computer does | Not started, on purpose |

## How it stays trustworthy

- **The agent points at things. It does not retype them.** It chooses which cards to
  show and which of your items go in them. Every email, number and date on a card is
  then read from your own data. If a model writes a sentence beside the cards, its
  numbers and dates are checked against those items too. The rest of that sentence is
  the model's own words and can be wrong, so AkashOS always shows who wrote it.
- **You know what an AI sees.** Connect one, and it gets your question plus names, titles
  and short extracts from the items that match. It never gets email addresses or anything
  that doesn't match. With no AI connected, nothing leaves your computer.
- **Every generated view is checked before it is drawn.** If something is wrong with
  it, you get a calm message and never a broken screen.
- **It works without an AI account.** AkashOS includes an invented sample life, and it
  says plainly when no model was involved.

## Look inside

- [How it is put together](docs/ARCHITECTURE.md)
- [The sample world](docs/SAMPLE_WORLD.md)
- [The design conversation](design/DIALOGUE.md)
