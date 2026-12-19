# Order by: a folder kept in an order

[Documentation](../README.md)

Fork only. rekordbox's **Sort Items** puts a folder's lists in name order once:
the next list you make in it goes to the end, and the folder is out of order
again. **Order by** keeps the folder in the order you chose, so a list made
later goes where that order puts it. Keep a folder newest first and a new list
is on top; keep it by name and a new list is among the others where its name
belongs.

## Use it

Right-click a folder, or the **Playlists** heading at the top of the tree, and
point at **Order by**:

| Choice | The folder's lists are |
| --- | --- |
| **Name (A to Z)** | in name order, the way Sort Items does it |
| **Name (Z to A)** | in the reverse of that |
| **Date created (oldest first)** | in the order they were made, the first one on top |
| **Date created (newest first)** | in the order they were made, the last one on top |
| **Manual (keep no order)** | left where they are, and no longer kept in an order |

A tick marks the order the folder is kept in now; Manual is ticked for a
folder that is kept in none (the usual case).

Choosing an order does two things:

1. The folder is put in that order at once, as one **Edit › Undo** step (named
   *Order Items*), the way Sort Items is. A folder that is in order already, or
   has fewer than two lists, writes nothing.
2. The folder is **kept** in that order. The choice is remembered, so it holds
   after you restart the app, and it holds for lists made by anything: you, a
   drop of tracks or a folder onto the tree, an import from a stick, the
   newest-tracks list, or the double-drop searcher making its lists in the
   library.

You can do it on an empty folder too: the next list made in it is the first to
be placed.

## What puts the folder back in order

A folder that is kept in an order is put back in it after any change that
brings a list or a folder into it, takes one out of it, or renames one in it:

- a list or folder made in it, or moved in from somewhere else;
- one deleted from it or moved out of it (and **Undo** of any of these);
- one renamed (only matters to an order by name).

Dragging the lists *within* the folder is yours to do and is left as you drag
it, until the next list comes or goes: that is the moment the folder is put in
order again. If you want to arrange a folder by hand for good, choose
**Manual**.

## Good to know

- One level, as Sort Items: the lists and folders directly in the folder are
  ordered together, by name or by date. A folder inside keeps its own order,
  unless you have kept that one in an order too.
- **Date created** is the day and time the list was made in the library. It
  does not change when you rename or move it. A list with no date counts as the
  oldest; lists made at the same moment stay where they are among themselves.
- **Name** is compared the way Sort Items does it, by the collation of the
  app's language.
- The order is written into the library, so the tree, a stick you export from
  here and the players on the link all show it. rekordbox shows the same order,
  but does not keep the folder in it.
- The **Playlists** heading can be kept in an order too. The `extras` folder is
  then placed by it like any other list, instead of staying first. Keep
  `extras › Double Possibilities` newest first and every pair list the searcher
  makes there lands on top.
- A folder that is deleted, or that the library you open does not have, loses
  its choice by itself.
- Undoing the Order by puts the lists back as they were; the folder stays kept
  in the order until you choose Manual, and is put in order again at the next
  list that comes or goes.
- Over a library that cannot be written to (rekordbox is running, or Library
  Protection is on) the menu is greyed. While the tree is being searched Order
  by is refused, as Sort Items is; Manual works.
