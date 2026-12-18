# The extras folder

[Documentation](../README.md)

`extras` is a folder at the top of the playlist tree, above your own lists, for
the lists that are made for you: the newest tracks list that RBX makes, and
what the double-drop searcher generates (its pair playlists, the artist lists,
the lists of a set). Keeping them there leaves your own tree tidy.

## How it gets there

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
- On a player the folder is the first one in PLAYLIST, and its first row,
  `extras - Playlist`, lists every track in it once (see
  [a folder as one list](link-folder-as-list.md)).
