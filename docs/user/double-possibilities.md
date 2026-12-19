# Calculate 10 Best Double Possibilities and Transition Possibilities

[Documentation](../README.md)

Fork only. Right-click a track and the app asks the double-drop searcher (the
Double Possibilities program that runs next to it) for the ten tracks that fit
it best as a double drop. Pick one and say which player it goes to.

There is a second entry for the other question: **Calculate 10 Best Transition
Possibilities** asks for the ten tracks that fit best *after* the one you
right-clicked, as the next track of a mix. It works the same way; what is
different is listed [below](#transitions).

## Use it

1. Right-click a track in any list and point at **Calculate 10 Best Double
   Possibilities**, below Remove Stems (the transition entry is right under
   it). Click it.
2. A small menu opens beside the entry with a spinner while the searcher
   works. It is usually a second or two.
3. The ten best come up, best first. A row's right edge shows the ear's
   percentage for the pair when the searcher has one. Few tracks have been
   measured so far, so for most tracks there is no percentage at all: the rows
   then show their key and tempo (`5A · 174`) and the last row says the order
   rests on key, tempo and energy. A dash means that one pair has no
   percentage while others in the list do. Pointing at a row shows its key,
   tempo, the searcher's own score and how far apart the two tracks are in key
   and tempo.
4. Click a track. The menu asks **which player** to load it into:
   - **Player 1** and **Player 2 (this window)**: the decks of this window,
     as many as the layout draws;
   - **CDJ 1, 2, 3 ... (LINK)**: the players on the link, told to load the
     track from the library the way a drop on their row in the LINK strip does.

   **Back to the list** returns to the ten without asking the searcher again.

The track you right-clicked is the one the partners are asked for, whatever
else is selected. Closing the menu forgets the list; the next right-click asks
again.

## Transitions

**Calculate 10 Best Transition Possibilities** is the same menu with the
question turned round: the track you right-clicked is the one that plays
first, and the ten are what to load next.

- The order is the one the searcher's own NEXT list has in its transition
  mode: key, tempo and energy, and the pairs real sets played one after
  another come first.
- There is no ear's percentage. The ear rates two drops sounding together,
  which says nothing about a track that follows. Every row shows its key and
  tempo (`5A · 174`); pointing at it shows the searcher's score and how far
  apart the two tracks are in key and tempo.
- The two entries do not share a list: asking one does not ask the other, and
  each has its own way back.

## On a player

A CDJ has no right-click, so the same questions are lists it can open. With
LINK on and the RBX source selected:

1. Load a track onto a deck from the RBX source, as usual.
2. On any player open PLAYLIST and then the **extras** folder. At its head
   there are two rows for each player that holds a track of ours: **Doubles 1
   · Title** and **Transitions 1 · Title**, then the same for player 2, and so
   on. The number is the player and the title is the track the list is made
   for.
3. Open a row. The player waits while the searcher works (a second or less),
   then lists the ten best of that track, best first: the tracks that fit it
   as a double drop for a Doubles row, the tracks that fit best after it for a
   Transitions row. SORT works as on any list.
4. Pick a track and load it as you load any other.

Good to know on a player:

- The rows are made when the folder is opened and the list when it is opened,
  so they always follow what the decks hold now; a row for a deck that has
  since taken another track names the new track.
- They appear only while the searcher is running (it is looked for on
  `127.0.0.1:8123`, or where `RBXPORT_DOUBLE_SEARCHER` says), so a player is
  never given a list that opens empty. If they are missing, start Double
  Possibilities.
- A deck that holds a track from a USB stick, or none, has no row: the player
  tells us only about the tracks it took from the library.
- The player's own MATCHING menu is rekordbox's related tracks and is left as
  it is.
- Nothing is written to the library, and nothing is added to the app's tree.

## What to know

- The searcher has to be running, in a version that has the partner search
  (`POST /suggest/partners`), and for the transitions one that also has its
  transition mode. If it is not running, the menu says so and **Try again**
  asks once more; an older searcher is told apart in words, and one that
  would answer a transition with doubles is not believed. It listens on
  `127.0.0.1:8123`; to use another address, start the app with
  `RBXPORT_DOUBLE_SEARCHER=host:port` set.
- The ten are tracks of this library. A track the searcher names that the
  library does not hold is left out, and the list says how many.
- Over a file the library does not hold (an Explorer file that was not
  imported) the entry is greyed: the searcher knows library tracks.
- A track with no key or no BPM has nothing to fit against; the menu says so
  instead of listing.
- It writes nothing: no playlist, no cue, no tag. Loading a player does not
  change the library either.
