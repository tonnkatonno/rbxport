# Tag into a playlist from a player (experimental)

[Documentation](../README.md)

With PRO DJ LINK on, a player's **TAG TRACK/REMOVE** button puts its track in
the Tag List. This experimental option makes the same press put the track in
one playlist you choose as well, so a playlist can be gathered from the
player's side, one press per track.

## Use it

1. Turn on PRO DJ LINK and select the RBX source on the player.
2. In the playlist tree, right-click an ordinary playlist and choose **Add
   Tracks Tagged on Players**. The playlist gets a **TAG** badge. An
   intelligent playlist takes no tracks by hand, so it does not offer the row.
3. On the player, highlight or load a track from the RBX source and press
   **TAG TRACK/REMOVE**. The player draws the track as tagged, and the track
   goes on the end of the marked playlist, unless it is in it already.
4. Press the button on the same track again. The track leaves the Tag List,
   and leaves the playlist if that was the press that put it there. A track
   the playlist held before, or that you added by hand, stays in it.
5. To stop, right-click the marked playlist and choose **Stop Adding Tracks
   Tagged on Players**, or press **Stop adding tagged tracks** in Preferences
   under PRO DJ LINK.

## Good to know

- One playlist is marked at a time. Marking another takes the mark off the
  first. The choice is kept with your preferences, so it is in force again
  after a restart, and it clears itself when the playlist is deleted or a
  different library is opened.
- The Tag List is answered first and keeps working as it always did, whether
  the playlist can take the track or not. A playlist that was deleted, or a
  library that cannot be written (rekordbox is running), is said in the log
  as a warning and nothing else happens.
- Clearing the Tag List on the player does not touch the playlist, and a
  press only takes out what it put in during this run of the app.
- The change is a library edit like any other, but it is not on the Undo
  list: take a track out of the playlist from its menu if one went in by
  mistake.
