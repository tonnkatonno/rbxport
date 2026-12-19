# The extras folder

[Documentation](../README.md)

`extras` is a folder at the top of the playlist tree, above your own lists, for
the lists that are made for you: the newest tracks list that RBX makes, and
what the double-drop searcher generates (its pair playlists, the artist lists,
the lists of a set). Keeping them there leaves your own tree tidy.

## How it gets there

- **At start** RBX makes sure `extras` holds a list called **Newest**: an
  intelligent playlist of every track not tagged `minimal`, the newest on top
  (the same list **Create Newest Tracks Playlist** makes). It is worked out
  each time you open it, so a track added later is in it and nothing has to be
  made again. The folder is made at the top when there is none.
  - If you made a Newest list with **Create Newest Tracks Playlist** before, it
    is moved into `extras` instead of making a second one.
  - A list called Newest that is already in `extras` is left as it is.
  - If the library has no My Tag called `minimal` yet, the list is made without
    it and holds every track; edit its rule once you have tagged them.
  - The list leaves out tracks of ten seconds or less (the searcher's marker
    tracks, which would otherwise head a list that is newest first); see
    [the newest tracks list](newest-tracks-and-my-tags.md).
  - Nothing is made in a library that is read-only (rekordbox is running, or
    Library Protection is on) or has no tracks.
  - Turn it off in **Preferences › Link › Keep a Newest list in the extras
    folder** if you delete the list on purpose, or it comes back at the next
    start.
- **Create Newest Tracks Playlist** makes the folder when there is none and
  puts the list into it.
- The searcher asks the local API for a folder path such as `extras` ›
  `Double Possibilities`; the API makes `extras` first of the top level the
  first time (see the [local API](../reference/local-api.md)).
- It is an ordinary folder. Rename it, move things in and out, or drag it
  elsewhere: the next list that is made finds a top-level folder called
  `extras` by its name (any case), and makes a new one at the top only when
  there is none.

## Things to know

- Only a folder that sits at the top level counts. An `extras` inside another
  folder is left alone and a new one is made.
- A list that was made earlier stays where it was made. Drag it into `extras`
  yourself, or ask the searcher to move the lists it made.
- To keep what the searcher makes there in an order (every new pair list on
  top, say), right-click the folder it lands in and choose **Order by**; see
  [Order by](order-by.md).
- On a player the folder is the first one in PLAYLIST, and its first row,
  `extras - Playlist`, lists every track in it once (see
  [a folder as one list](link-folder-as-list.md)).
