# A web page in Files runs in a web view, served from its own folder by the app

On Windows, Files runs a `.html` file in the kit's web view
(`kit/app-kit/src/web_view.rs`, WebView2), beside the work, with its
relative files intact. The app serves each opened folder as a site of its
own, from a scheme of the app's own, and reads each request from the node's
read-only folder route, which confines it to that folder
(`areas/files/app/src/live.rs`). The same web view plays sound and video,
shows PDFs and turns 3D models. On Linux, where a GPUI window cannot hold a
web view, Files opens a page at its own path in the system's browser, once
each time it is asked for, when the file is on this computer; for another
device's file it says why it does not run. Media and models open in the
system's own program.

We chose this because agents make HTML prototypes that are only seen by
running them, and running one beside the work is what the panel is for.

## Considered options

- **A viewer of our own.** Rendering HTML natively would be a browser
  engine; the system has one. The same holds for a player or a model viewer
  of our own: the web view plays what a browser plays, and three.js, shipped
  with the app, reads every model format asked for.
- **Loading from the node's address.** The page would get the node's origin,
  where its scripts could call the node's API, and the node would have to be
  reachable from the web view. Served through the app, the page has only its
  folder.
- **Only the system's browser.** Opening a copy breaks its relative files
  and takes the user out of the app.
- **Drawing popups through the web view.** A child window cannot be drawn
  under the app's popups. The kit hides the web view while a popup, menu or
  layer overlaps it, which costs a moment of blank page.

## Consequences

- The app takes on serving folders and coordinating a native child window
  with its own drawing.
- An Escape the page leaves unhandled comes back to the app, which handles it
  once, as the stack would (ADR 0002).
