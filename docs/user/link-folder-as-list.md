# A folder as one list on a player

[Documentation](../README.md)

A player on PRO DJ LINK can open a playlist folder, but it has no way to look
at the folder as a whole, which the app's tree does when you click a folder.
So the RBX source starts the menu of every folder that holds something with
one more row, named after the folder and ` - Playlist`. That row is the
folder as a list.

## Use it

1. Turn on PRO DJ LINK and select the RBX source on the player.
2. Open PLAYLIST and open a folder. Its first row reads, for a folder called
   `Neuro`, **Neuro - Playlist**, above the folder's own playlists and
   sub-folders.
3. Select that row. The list holds every track in the folder: all its
   playlists and the playlists of its sub-folders, each track once, in the
   order the app lists a folder in. The player's SORT works on it as on any
   list.

## Good to know

- Nothing is written to the library and nothing is added to the app's tree:
  the row exists only in what the player is sent, so the tree has no extra
  playlists in it.
- Every folder has its own row. A sub-folder offers the list of what is below
  it, and the folder above offers the list of all of it.
- An intelligent playlist in the folder counts by what its rule admits at the
  moment the list is opened.
- A folder with nothing in it offers no row, and neither does the top of the
  tree.
- The row is offered to every player on the RBX source, the stem player's
  source included.
