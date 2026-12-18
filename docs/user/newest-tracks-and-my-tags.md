# My Tag on a whole folder, the tag filter and a newest-tracks list

[Documentation](../README.md)

Three small things that work together: put a My Tag on every track of a
folder, narrow the track list by tags (including "does not have this tag"),
and keep a playlist of the newest tracks without the ones you do not want in
it. Example: tag your `minimal` folder `minimal`, then list the newest tracks
that are not `minimal`.

## Put a My Tag on every track of a folder

1. Right-click a folder, a playlist or an intelligent playlist in the tree and
   choose **Add My Tag to All Tracks**.
2. Type the tag's name. A tag the library has is found by name (case does not
   matter) and used as it is. A name nobody has makes a new tag at the end of
   the category chosen below the field. A name two categories share asks which.
3. Press **Add**. Every track of the playlist gets the tag, and for a folder
   every track of the playlists below it at any depth, each track once.

**Remove My Tag from All Tracks** takes a tag the library has off the same
tracks.

This is the library's own My Tag, the one in the My Tag panel, so rekordbox
and the players see it too. The whole run is one Undo step. Undo takes the tag
off the tracks again; a tag that was made for it stays, as the panel's own new
tags do.

- The tracks are tagged as they are now. A track that joins the folder later
  is not tagged: choose the row again. Tracks that have the tag already are
  left alone.
- It writes one track at a time, about twenty a second: a folder of 350 tracks
  takes some seconds, a big one a minute or more. Library edits wait for it.
- It needs a library that can be written: not while rekordbox is running, and
  not with Library Protection on.

## Filter the list by tags

Open the **Track Filter** with the filter button next to the search field. After
the BPM, key, rating and colour lists there is one column for each My Tag
category.

- Click a tag: the tracks must have it. Click it again: the tracks must **not**
  have it, drawn `!minimal`. Click once more: off. The first click in a column
  that is not ticked ticks it.
- **AND** in a column keeps the tracks that pass every pick of the column,
  **OR** the tracks that pass any one. A pick is a yes or a no about one tag,
  so `!minimal` and `warm` with OR passes a track that lacks `minimal` or has
  `warm`.
- Columns combine with each other and with the other lists with AND. Unticking
  a column puts its picks aside without losing them, and **RST** clears
  everything.

Picking `!minimal` alone gives the tracks without the `minimal` tag, in the
list that is open, with the search applied.

## A playlist of the newest tracks

Right-click **Playlists**, a folder or a playlist and choose **Create Newest
Tracks Playlist**. The intelligent playlist editor opens with the name
`Newest`, the rule **My Tag does not contain** `minimal` (when the library has
a tag of that name; otherwise pick the tag to leave out, or change the rule)
and **Time > 10** (seconds), and **List the newest tracks first** ticked.
Press OK. The list is made in the
[extras folder](extras-folder.md), wherever you clicked; a second list of the
same name is not made there. You do not have to do this by hand: at start RBX
makes the list in `extras` when there is none, and moves one you made before
into it (switch in Preferences › Link).

- It is an ordinary intelligent playlist, so it stays current by itself: a
  track you add or tag changes its place in the list the next time it opens,
  and nothing has to be rebuilt.
- **Time > 10** leaves out the tracks of ten seconds or less. The double-drop
  searcher puts one-second silent marker tracks in the library (`DUPLA 33%`,
  `vege`) for the lists on the players; they are brand new the day they are
  made, so without this rule they would head a list that is newest first. A
  Newest list made before this rule existed gets the condition added at the
  next start, when its rule is still the first one (just the My Tag
  condition); a rule you changed is left as it is.
- Newest is by **Date Added**, the day the track came into the library; the
  tracks added on the same day show the last one on top. Release Date is not
  used because most tracks have none.
- The playlist is on the player's browse list over PRO DJ LINK, in the same
  order, like any playlist of the library.
- To change it, right-click it and choose **Edit the Intelligent Playlist**.
  The same box turns the order on or off on any intelligent playlist.

A rule says which tracks are in a list and never in which order, so rekordbox
itself lists an intelligent playlist oldest first. The newest-first order is
rbxport's own: it is kept with your preferences, applies in the track list and
over LINK, and is not in the library. A USB stick exported from the playlist
keeps the library's order. The mark clears itself when the playlist is deleted
or a different library is opened.
