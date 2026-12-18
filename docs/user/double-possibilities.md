# Calculate 10 Best Double Possibilities

[Documentation](../README.md)

Fork only. Right-click a track and the app asks the double-drop searcher (the
Double Possibilities program that runs next to it) for the ten tracks that fit
it best as a double drop. Pick one and say which player it goes to.

## Use it

1. Right-click a track in any list and point at **Calculate 10 Best Double
   Possibilities**, below Remove Stems. Click it.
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

## What to know

- The searcher has to be running, in a version that has the partner search
  (`POST /suggest/partners`). If it is not running, the menu says so and **Try
  again** asks once more; an older searcher is told apart in words. It
  listens on `127.0.0.1:8123`; to use another address, start the app with
  `RBXPORT_DOUBLE_SEARCHER=host:port` set.
- The ten are tracks of this library. A track the searcher names that the
  library does not hold is left out, and the list says how many.
- Over a file the library does not hold (an Explorer file that was not
  imported) the entry is greyed: the searcher knows library tracks.
- A track with no key or no BPM has nothing to fit against; the menu says so
  instead of listing.
- It writes nothing: no playlist, no cue, no tag. Loading a player does not
  change the library either.
