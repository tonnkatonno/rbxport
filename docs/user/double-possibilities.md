# Calculate 10 Best Double Possibilities and Transition Possibilities

[Documentation](../README.md)

Fork only. Right-click a track and the app asks the double-drop searcher (the
Double Possibilities program that runs next to it) for the tracks that fit it
best as a double drop: ten, or as many as you set ([below](#how-many-and-from-where)).
Pick one and say which player it goes to.

There is a second entry for the other question: **Calculate 10 Best Transition
Possibilities** asks for the tracks that fit best *after* the one you
right-clicked, as the next track of a mix. It works the same way; what is
different is listed [below](#transitions). Both entries are named after the
number you set: with 25 they read **Calculate 25 Best Double Possibilities**
and **Calculate 25 Best Transition Possibilities**.

## Use it

1. Right-click a track in any list and point at **Calculate 10 Best Double
   Possibilities**, below Remove Stems (the transition entry is right under
   it). Click it.
2. A small menu opens beside the entry with a spinner while the searcher
   works. It is usually a second or two.
3. The best come up (ten unless you set another number). A header row over the
   list says what the figures are: **Score** and **Ear**, and a small arrow
   marks the one the list is ordered by. Its left side says what the list was
   picked by (`Best by ear %`, `Best by score` or `Random pick`; see
   [below](#how-many-from-where-and-in-what-order)).
   - **Score** is the pair score the searcher's double bar shows: how likely
     the software thinks you would call the two a double. It needs the
     searcher's trained pair model; without one the column is left out and a
     line at the foot says so. A dash is a pair it cannot score.
   - **Ear** is the ear's percentage for the pair when the searcher has one.
     Few tracks have been measured so far, so for most tracks there is no
     percentage at all: where the list has no score either, the rows then show
     their key and tempo (`5A · 174`) and the last row says the order rests on
     key, tempo and energy. A dash means that one pair has no percentage while
     others in the list do.

   Pointing at a row shows its key, tempo, the ear's percentage and the score,
   how close the searcher found the two in key, tempo and energy
   (*closeness*, 0 to 100), and how far apart they are in key and tempo.
   A score the searcher has not worked out before takes about half a second a
   pair, so the first list for a track can take ten seconds or more; the next
   one comes at once. If it ran out of time, the foot of the menu says how many
   scores are still being worked out: open the list again in a minute.
4. Click a track. The menu asks **which player** to load it into:
   - **Player 1** and **Player 2 (this window)**: the decks of this window,
     as many as the layout draws;
   - **CDJ 1, 2, 3 ... (LINK)**: the players on the link, told to load the
     track from the library the way a drop on their row in the LINK strip does.

   **Back to the list** returns to the list without asking the searcher again.

The track you right-clicked is the one the partners are asked for, whatever
else is selected. Closing the menu forgets the list; the next right-click asks
again.

## Transitions

**Calculate 10 Best Transition Possibilities** is the same menu with the
question turned round: the track you right-clicked is the one that plays
first, and the list is what to load next.

- The order is the one the searcher's own NEXT list has in its transition
  mode: key, tempo and energy, and the pairs real sets played one after
  another come first.
- There is no ear's percentage and no pair score. The ear rates two drops
  sounding together, which says nothing about a track that follows. Every row
  shows its key and tempo (`5A · 174`); pointing at it shows the searcher's
  closeness figure and how far apart the two tracks are in key and tempo.
  The settings for picking and ordering below do not touch it.
- The two entries do not share a list: asking one does not ask the other, and
  each has its own way back.

## How many, from where, and in what order

**Preferences › Advanced › Browse › Double Possibilities** has these settings,
and they hold for the menu entries and for the lists on a player alike. A
change takes effect at once; nothing has to be restarted.

- **The length of the lists**: 1 to 50 tracks, ten at first. The menu entries
  are named after it, and a list on a player holds that many rows.
- **Only from the searcher's narrowing**, on at first. The searcher's REVIEW
  screen can be *narrowed* (its **Szűkítés**) to some playlists and folders,
  and the pairs it offers for rating then come only from those. With this on,
  the partners come only from those playlists and folders too, whichever way
  the list is asked for; the track you right-click can be anywhere. A line at
  the foot of the menu says it (`Narrowed to 6 playlists / folders (3,455
  tracks)`), so a shorter list, or one without a track you know, is not a
  mystery. With it off, or while the searcher has no narrowing set, the whole
  library is in play. If the narrowing leaves nothing that fits, the menu
  says **No partner found** and gives the searcher's reason, with how big the
  narrowing is.
- **Pick the best by** (doubles only), **Ear's percentage** at first: which
  tracks make the list.
  - *Ear's percentage*: the searcher's own order. It also counts how often you
    have played a track and its energy, as the taste level on the searcher's
    REVIEW tab says, so the ear's percentages alone are not in strict order.
  - *Score*: the pair score. A score is worked out for one pair at a time, so
    the searcher scores the closest tracks by the ear's percentage (at least
    sixty, three times the length of the list for a long one) and takes the
    best of those. The first list for a track is slow (a quarter of a minute
    or more for a long one); what it does not finish in time it finishes by
    itself, and the next list is quick.
  - *Random*: any of the tracks the searcher's gate lets through, which are
    those whose key, tempo and energy fit, so a random list is a random
    sample of tracks that could work. Each time it is a different sample.
- **Order the list by** (doubles only), **Ear's percentage** at first: how the
  picked tracks are listed. *Score* puts the best pair score first; *As
  picked* keeps the order the searcher chose them in. Picking happens first:
  ordering never brings in a track the pick left out.
- **Show the Score column**, on at first: the menu's list of doubles shows the
  pair score next to the ear's percentage. Turn it off to spare the searcher
  the scoring when the list is picked and ordered by the ear's percentage. A
  list picked or ordered by the score shows the column either way. The lists
  on a player have no columns, so this does not show there; picking and
  ordering by the score does hold, with only a few seconds for the scoring.
- **Two lists of doubles**, off at first: the track menu gets a second
  *Calculate … Best Double Possibilities* entry, and a player's **extras**
  folder a second list of doubles, so you can look at both ways of picking at
  once. The first entry is picked by what **Pick the best by** says; the
  second by the other of the ear's percentage and the score (after a random
  pick, by the ear's). With the setting on, each entry says what it is picked
  by in brackets: *Calculate 25 Best Double Possibilities (by ear %)* and *…
  (by score)*. They are two separate asks, each opened on its own: the second
  costs nothing until you open it, and then it scores its candidates the
  first time for a track, which takes longer (the pairs the first list scored
  are not worked out again). Transitions are not affected.

## On a player

A CDJ has no right-click, so the same questions are lists it can open. With
LINK on and the RBX source selected:

1. Load a track onto a deck from the RBX source, as usual.
2. On any player open PLAYLIST and then the **extras** folder. At its head
   there are two rows for each player that holds a track of ours: **Doubles 1
   · Title** and **Transitions 1 · Title**, then the same for player 2, and so
   on. The number is the player and the title is the track the list is made
   for. With **Two lists of doubles** on there are three: **Doubles (ear) 1 ·
   Title**, **Doubles (score) 1 · Title** and **Transitions 1 · Title**; the
   words in brackets say what each list is picked by, the first by what you
   chose and the second by the other.
3. Open a row. The player waits while the searcher works (a second or less),
   then lists the best of that track, best first, as many as you set: the
   tracks that fit it as a double drop for a Doubles row, the tracks that fit
   best after it for a Transitions row. SORT works as on any list.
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
- The partners are tracks of this library. A track the searcher names that the
  library does not hold is left out, and the list says how many. The searcher
  is asked for up to twice as many as the list holds (50 at most), so a few
  missing tracks do not make it short.
- Over a file the library does not hold (an Explorer file that was not
  imported) the entry is greyed: the searcher knows library tracks.
- A track with no key or no BPM has nothing to fit against; the menu says so
  instead of listing.
- It writes nothing: no playlist, no cue, no tag. Loading a player does not
  change the library either.
