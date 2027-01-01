---
lang: en
title: Privacy notice
description: How openbikecomputer.com processes personal data. English translation of the Datenschutzerklärung.
---

# Privacy notice

This page is a translation of the [Datenschutzerklärung](../datenschutz/). If the two
versions differ, the German version applies. The section numbers are the same.

## 1. Controller

The controller as defined in Art. 4(7) GDPR is:

<address>
  Timo Hüser<br>
  Scharnhorststraße 32<br>
  79331 Teningen<br>
  Germany<br>
  E-mail: <a href="mailto:openbikecomputer@proton.me">openbikecomputer@proton.me</a>
</address>

## 2. Overview

The start page, the documentation and the blog are static pages. They set no cookies. They
use no analytics services, tracking pixels, advertising, externally loaded fonts, social
media plugins or error trackers. When you open a page, the host only receives the
connection data it needs to deliver the page and to keep it secure. The contact page sends
its form only when you press "Send" (section 11).

The route planner at `/plan/` also loads map tiles and map data. It checks for new firmware
after you connect a device. It processes the files you select and the device data locally in
the browser. It sends search requests and routes to a server of the controller. Sections 6 to 9
give the details.

## 3. Hosting at Cloudflare

The website is delivered by a **Cloudflare Worker** of Cloudflare, Inc., 101 Townsend St., San
Francisco, CA 94107, USA (section 4). The Worker only sends the files of the website.

When you open a page, Cloudflare receives your IP address, the requested file and the other
data that your browser transmits, such as the browser identifier (user agent).

The purpose is the technical delivery of the website and its security and stability. The
legal basis is Art. 6(1)(f) GDPR. The legitimate interest is a working website that is
protected against attacks. The website cannot be opened without transmitting the IP address.

The Worker writes no access data: its logs and traces at Cloudflare are switched off. The
controller does not analyze Cloudflare access logs and receives no visitor statistics.

## 4. Transfers to the USA

Cloudflare, Inc. is based in the USA and is certified under the
**EU-U.S. Data Privacy Framework**. For certified companies, the European Commission has
decided that the level of data protection is adequate. Where the data described in this
notice is transferred to the USA, the transfer rests on Art. 45(1) GDPR. You can check the
certification in the
[Data Privacy Framework participant list](https://www.dataprivacyframework.gov/list). If
the adequacy decision ceases to apply, the Standard Contractual Clauses under Art. 46(2)(c)
GDPR in the data processing agreement of Cloudflare apply. Section 7.3 applies to
the photos from Wikimedia Commons.

## 5. Encryption

The website is delivered only over TLS-encrypted connections (HTTPS).

## 6. Connections for the device map

For the following requests, your IP address is transmitted to the server concerned. This is
technically necessary so that the server can send the requested data back to the browser.
The legal basis in each case is Art. 6(1)(f) GDPR.

### 6.1 Map tiles

The area page of the route planner loads parts of map files from `maps.openbikecomputer.com`.
Cloudflare receives your IP address, the requested file and the byte range. These can reveal
the map area. The route data itself stays on your device.
The map's fonts and symbols come from the same host. The route planner reads the active
release from the catalog on `maps.openbikecomputer.com` (section 6.3).
The tiles load when you open a map. The legitimate interest is to show the map needed to
select a region and view routes or recorded rides.

### 6.2 Check for new firmware

After you connect an OpenBikeComputer, the route planner requests the current firmware description
once from `updates.openbikecomputer.com`. It is delivered through **Cloudflare R2** of
Cloudflare, Inc., 101 Townsend St., San Francisco, CA 94107, USA. When you press "Update" on
the Device page, the route planner also downloads the update package from the address that the
firmware description names. For the current releases, this is the same host. To limit misuse,
Cloudflare counts the requests of each IP address and keeps a request that it blocks, as in
section 7.1.

The request contains neither the serial number nor the installed firmware version. The
comparison takes place locally in the browser. Without a connected device, the file is not
requested. The legitimate interest is to point out available updates, in particular updates
that matter for security.

### 6.3 Map data through Cloudflare R2

The catalogs, previews, cell directories and map cells are also delivered through Cloudflare
R2 from `maps.openbikecomputer.com`. The planner catalog names the active release. It loads when
you open a page of the route planner that shows a map or the device. The device catalog loads
when you open the area page, and when the Device page shows or sends a map that waits. The route
planner requests further files according to your selection. From the requested cells,
Cloudflare can see the approximate map area that you selected.

The same host delivers the picture of the Home page of the route planner, and the cover pictures
of signed routes on the Explore page and on the page of a signed route. The picture of the Home
page loads when you open the Home page. A cover picture loads for a route that a list or a page
shows. From the cover pictures, Cloudflare can see the approximate area of these routes.

The R2 bucket in use has **no EU jurisdiction restriction**. Cloudflare is therefore not
required to limit storage or processing to the EU. Section 4 applies to transfers to the
USA.

The controller has **not enabled Logpush** for R2. The controller therefore does not export
or analyze R2 access logs. In R2 the controller uses only summarized operating metrics, such
as the number and size of requests. **Network Error Logging** is also disabled. The browser
sends no such error reports to Cloudflare. Regardless of this, Cloudflare can process
technical data to the extent that the delivery, the security and the operation of the
service require.

The legitimate interest is to provide map data that is updated independently and is too
large to include in the website.

## 7. Route planner

The route planner at `/plan/` is a separate application. For route planning it connects to
`releases.openbikecomputer.com` (section 7.1) and
`maps.openbikecomputer.com` for the maps, catalogs and pictures (section 6.3). The legal
basis is Art. 6(1)(f) GDPR. The legitimate interest is to provide the planner that you
requested. Section 7.2 applies to your location. The planner connects to
`commons.wikimedia.org` and `upload.wikimedia.org` only after you ask for a photo (section 7.3).

### 7.1 Tiles, search and route calculation

**Map tiles.** Map and terrain tiles, the map's fonts and symbols, the map layers, the files of
the 3-D view TrailView and the files of the signed routes come from
`maps.openbikecomputer.com` through Cloudflare R2 (section 4). Cloudflare receives your IP
address, the requested file and, for partial downloads, the byte range.
From this, Cloudflare can see the map area. To name a point after the nearest town, the route
planner also loads the map tiles within 3 km of the point and reads the names of the towns from
them.
It does this for the top of each climb of a route or a ride that you open, for the start of a
ride, and for a start or a finish that you set on the map. Such a tile covers an area of 10 to
20 km.

The controller does not analyze Cloudflare access logs. To limit misuse, Cloudflare counts the
requests of each IP address to `maps.openbikecomputer.com`
for up to 60 seconds. For a request that it blocks, Cloudflare keeps the IP address, the
requested address, the browser identifier, the country and the network of the IP address for
31 days in a security log that the controller can see.

**Search and route calculation.** Search and route calculation run on a server of the
controller at `releases.openbikecomputer.com`. The server is hosted by **Contabo GmbH**,
Aschauer Straße 32a, 81549 Munich, Germany, as a processor under Art. 28 GDPR. Outside the
case in the next paragraph, no transfer to a third country takes place. The server calls no
external search or routing services.

While an attack overloads the server, the controller can route the connections to
`releases.openbikecomputer.com` through Cloudflare (section 4), which acts as a processor under
Art. 28 GDPR, and turns this off when the attack has ended. Cloudflare then receives each request
below with its content and your IP address, also your location under section 7.2, passes it to
the server, returns the answer, and counts the requests of each IP address and keeps a request
that it blocks as for the map tiles. Section 4 applies to the transfer to the USA. The legitimate interest is to keep the planner available during the
attack.

The server receives:

- for place suggestions in the route planner, after a pause in typing, the text of the
  possible place or address and the visible map area rounded outwards to hundredths of a
  degree. These requests omit your planned route, trip dates, device location and search
  history. The planner suggests categories in your browser.
- for a search: the text you enter, a map area, the start date and the planned route with
  waypoints, daily stages and labels. The map area is the visible map; on the Home page it is
  the area of your newest route. The search fields of the Home page, the Routes page and the
  Explore page send the text while you type. If you ask for it, your location under section
  7.2 is added.
- without a search field: the route planner asks the search for the name of a point that you
  set, for the details of a place whose card you open, and for places to sleep along a planned
  route of several days. Each request contains the position of that point or place, or the
  planned route.
- for a route calculation: the waypoints and the profile. When you import a GPX file and
  choose "Plan it on roads", the positions of the line of the file (section 9).
- with every request: your IP address.

The application keeps no log of requests. To give each client a fair share of the server, it
orders the waiting requests by IP address in memory, for as long as they wait. For this it also
counts in memory how long the requests of each IP address used the server, and forgets the time
of a request one minute after the request ends. The web server Caddy keeps no access log. Three
cases write to the system log, each without the IP address.
If a service behind Caddy does not respond, for example during an update, Caddy writes the
time and the error message, and no requested address. When a service fails on a request, it
writes the error. When the search reads a sentence as a request that it does not support, it
writes the parts that it read from the sentence, such as the name of a place. The system log
deletes its entries after seven days.

### 7.2 Location

The location function of your browser runs only when you ask for your position, and the
browser asks you first. In the planner, this is a search that needs your position, such as
"Near me", or a route to a place while the plan has no start. On the Explore page, this is
"My location" as the start. This is your consent under Art. 6(1)(a) GDPR and § 25(1) TDDDG.
You can withdraw your consent at any time with effect for the future in the location
permission settings of your browser.

In the planner, the location is sent with each search of the next five minutes to the server
in section 7.1, to sort results near you or to route from your position. It is not stored.

On the Explore page, the location becomes the start point of the search. It is not sent to the
server in section 7.1. The route files around the start point load from
`maps.openbikecomputer.com` (section 7.1), so Cloudflare can see the approximate area. The
start point stays in this browser with the last searches (section 8) and in the address of the
page, until you remove it.

### 7.3 Photos of places

The card of a place can offer a photo from Wikimedia Commons. The route planner loads the
photo only after you press "Show photo" in the card, or after you chose "Always show photos"
there. Before that, nothing is sent to Wikimedia.

When a photo loads, the route planner asks `commons.wikimedia.org` whether the photo is
unchanged. The request contains the page number of the photo on Wikimedia Commons. If the
photo is unchanged, the browser loads it from `upload.wikimedia.org`, with the file name of
the photo in the address. Both servers are operated by the Wikimedia Foundation, Inc.,
1 Sansome Street, Suite 1895, San Francisco, CA 94104, USA. They receive your IP address, the
requested address and the usual request data of the browser, such as the browser identifier
(user agent). The Wikimedia Foundation decides by itself how it uses this data. The
[privacy policy of the Wikimedia Foundation](https://foundation.wikimedia.org/wiki/Policy:Privacy_policy)
applies.

The legal basis is your consent (Art. 6(1)(a) GDPR). For this transfer to the USA, the
controller relies on no adequacy decision and on no appropriate safeguards. The transfer rests
on your explicit consent under Art. 49(1)(a) GDPR. The risk is that authorities in the USA
can access the data under the law there, and that you cannot enforce your rights there as
you can in the European Union.

"Show photo" applies to one photo. "Always show photos" applies to each photo until you
withdraw it: set the row "Place photos" on the Settings page of the route planner to "Ask
first". From then on, the planner asks again before each photo. Section 8 says where the
choice is stored.

## 8. Storage on your device

The light/dark switch of the website, and the row "Look" on the
Settings page of the route planner, store your chosen appearance locally in `localStorage`
under `obc-theme`. Without a choice, your browser setting applies.
The value is not sent to a server. It stays stored until you delete the website data in your
browser.

The web application uses local device storage. The route planner uses `localStorage`, `sessionStorage`, the
browser database *IndexedDB*, the browser's *Origin Private File System* (OPFS) and the
browser's *Cache Storage*. This data stays on
the device that you use, except where the table below says that it leaves the browser.

| Data | Purpose and duration |
| --- | --- |
| Skins you save yourself, with names and colors | Only after you press "Save" in the colour editor of the area page. Kept until you delete them with the delete function or delete the website data. |
| Data of the 3-D view TrailView (Cache Storage `trailview-*`): terrain cells, house records and stamps that TrailView calculates from the map tiles, the terrain tiles that it downloads, and the files of the trees, plants, animals and small objects that it downloads with the website | Saved when TrailView draws a region, also for the cover image of a route or a ride, so that TrailView does not calculate or download them again at a later visit. Each kind has a size limit, together 296 MiB; past it, the entries that were used least recently are deleted. The data of another map release or of another version of TrailView is deleted when TrailView opens its store; the terrain tiles and the files of the models stay until the size limit deletes them. Kept until then or until you delete the website data. |
| Map cells and working files in OPFS | Needed for large maps during download and assembly. The cells and the assembled map are deleted after the run. Sort files are removed at the end of the run. Files that a stopped run leaves are removed at the start of the next run at the latest. |
| Library of the route planner (IndexedDB `obc-library`): routes, the changes of a route that you did not save, rides with their files and their photos, and cover images | The planner saves a route when you press "Save", and a ride when you add it, so that your library stays in this browser. It keeps the changes of a route that you did not save as a draft in this browser until you save the route, discard its changes or delete the route; a save of the same route in another tab also deletes the draft. A backup file does not hold drafts. In `sessionStorage` under `obc-draft`, a tab keeps the id of the route whose draft it writes, so that a reload continues the changes; the browser deletes it with the tab. For a photo that you add to a ride, it saves a smaller copy with the time of the photo, or with the GPS place of the photo when the time gives no place on the ride; it does not save the original file. A backup file that you save holds these copies. Kept until you delete it, use "Delete all" on the Settings page, or delete the website data. For each route and ride that came from a device or went to it, the library also keeps the id of the memory card of the device. It also keeps which route is open, the map area that you chose for the device, and what the sync still has to send or delete. It leaves the browser only in a backup file that you save, as a request under sections 7.1 and 9, and with the device sync: the route planner sends routes over USB to the device that you connected (section 9), and before it sends a route, it sends its waypoints to the route calculation under section 7.1. |
| Remembered device (`obc-device`): the serial number of the device, the id of its memory card, the time of the last sync, the name, the object id and the area of the map on the card, the ids and the versions of the colours (map styles) of a map that this browser sent, the number of routes and the bytes on the card, the size and the free space of the card, the number of rides that came from it on the current day, and the ids of the rides on it that the library does not take | Only after you press "Connect" on the Device page, so that the sync works with this device at a later visit. Each sync updates it. Kept until you press "Connect" with another device, or a sync finds another memory card, which replaces it, or until you delete the website data. "Delete all" on the Settings page does not delete it. |
| Rides on a trainer (IndexedDB `obc-indoor`): each ride with its file, which holds the time, the place on the route, the speed, the power, the cadence and, with a heart rate sensor, the heart rate; a picture of the 3-D view at the end of the ride, and cover images; and a copy of each route that you ride | The route planner saves the copy when you open a route to ride it indoors, and the ride while it goes on, so that you can ride on at a later visit. It does not save a ride of less than 20 seconds. A ride is kept until you delete it. The copy of a route stays when you delete the route or its rides. "Delete all" on the Settings page and the deletion of the website data delete the rides and the copies. They are not in a backup file. They leave the browser only as a request under section 7.1: when you open a route to ride it, its waypoints go to the route calculation. |
| Settings of the rides on a trainer (`obc-ride-mass`, `obc-ride-workout`): your weight with bike and bags, and the workout that you chose with its time, its numbers and whether a rider rides ahead of you | Only after you change them, so that the next ride begins with them. Kept until the next change or until you delete the website data. "Delete all" on the Settings page does not delete them. They are not sent to a server and are not in a backup file. |
| Settings of the route planner (`obc-settings`): units, maximum heart rate, threshold power, and whether place photos load without a question (section 7.3) | So that the settings you chose are kept at a later visit. The device sync also writes the maximum heart rate and the threshold power that a ride from the device gives, when no value is set or the set value is older than the ride. Kept until the next change or until you delete the website data. The values go into a backup file that you save. |
| Places of the planner map (`obc-planner-places`): the kinds of places that the map shows, and the highlighted kind | Only after you change a kind or the highlight in the control for the kinds of places on the planner map, so that the map shows the same places at a later visit. Kept until the next change or until you delete the website data. It is not in a backup file. |
| Searches of the Explore page (`explore-day-query`, `explore-searches`): the last search, and the last three searches that you ran, each with its day, its start point, the ways to get there, the length, the climb, the shape, the grade and the wishes. The start point can be your location (section 7.2) | The last search is saved when you open the Explore page and at each change, so that the page opens with it at a later visit. A search that you run is saved so that the search field offers it again. Kept until a newer search replaces it or until you delete the website data. "Delete all" on the Settings page does not delete it. It is not sent to a server and is not in a backup file. |

Saving and reading the working data for a short time, saving the library of the route
planner, the rides on a trainer, the remembered device, the TrailView data, the searches of the
Explore page and chosen settings, and saving a skin that you explicitly saved are necessary for the function that you
requested (§ 25(2) no. 2 TDDDG). These processes need no consent.

## 9. Local processing of files and device data

The device demo, the conversion of selected route files and the assembly of the map run
locally in the browser. Files that you select or drag into the window are not uploaded. This
applies in particular to route files and rides, which contain position data. Only these
positions from them go to the server in section 7.1:

- When you import a GPX file and choose "Plan it on roads", the positions of its line go to
  the route calculation. They hold no times.
- A route that you plan or change is calculated on the server.

A WebUSB connection exists only after you confirm a device in the browser's selection
dialog. The data flows directly between the browser and the device.

For a ride on a trainer, the browser connects over Bluetooth to the trainer and to the heart
rate sensor, each only after you confirm it in the browser's selection dialog. The data flows
directly between the browser and these devices.

## 10. External links

Links to the source code repository, to OpenStreetMap and to technical references are opened
only after a click. There is no prefetch. After you click, the privacy policy of the
provider concerned applies. Contributions to GitHub issues or pull requests can be public,
according to the settings there.

## 11. Contact by e-mail and contact form

When you send a message to `openbikecomputer@proton.me` or through the
[contact form](../contact/), the sender address, the name, the content and any details that
you give voluntarily are processed to handle your request. The legal basis is Art. 6(1)(f)
GDPR. The legitimate interest is to answer requests. If a request aims at the preparation of
a contract, Art. 6(1)(b) GDPR also applies.

The mailbox is operated through **Proton Mail** of Proton AG, Route de la Galaise 32, 1228
Plan-les-Ouates, Geneva, Switzerland. For Switzerland, an adequacy decision of the European
Commission exists under Art. 45 GDPR. The
[privacy policy of Proton](https://proton.me/legal/privacy) applies in addition.

**Contact form.** When you press "Send", the browser sends your name, your e-mail address and
your message to `contact.openbikecomputer.com`. This is a Cloudflare Worker of Cloudflare,
Inc. (section 4), which acts as a processor under Art. 28 GDPR. Cloudflare receives your IP
address with the form. The Worker checks the form and has Cloudflare send it as an e-mail to
the controller. Cloudflare Email Routing forwards this e-mail to a **Gmail** mailbox of Google
Ireland Limited, Gordon House, Barrow Street, Dublin 4, Ireland. Google may process the data
at Google LLC in the USA, which is certified under the EU-U.S. Data Privacy Framework
(section 4). The [privacy policy of Google](https://policies.google.com/privacy) applies in
addition. The Worker stores nothing, and its logs and traces at Cloudflare are switched off. To
limit misuse, Cloudflare counts the requests of each IP address to
`contact.openbikecomputer.com` for up to 60 seconds, and keeps a request that it blocks as in
section 7.1. The form sets no cookie and stores
nothing on your device.

Obvious spam is deleted immediately. Other messages are deleted six months after the matter
is closed at the latest. A longer storage period applies only if statutory retention duties
or the assertion, exercise or defense of legal claims require it.

## 12. Your rights

Where the legal requirements are met, you have the right of access (Art. 15 GDPR),
rectification (Art. 16 GDPR), erasure (Art. 17 GDPR), restriction of processing (Art. 18
GDPR) and data portability (Art. 20 GDPR).

Where processing rests on Art. 6(1)(f) GDPR, you have the right under Art. 21 GDPR to object
on grounds relating to your particular situation. An informal message to the address in
section 1 is enough.

You can withdraw a consent that you gave at any time under Art. 7(3) GDPR with effect for
the future. The lawfulness of the earlier processing remains unaffected.

Independently of this, you have the right under Art. 77 GDPR to lodge a complaint with a
data protection supervisory authority, in particular at your place of residence, your place
of work or the place of the alleged infringement. The authority responsible for the
controller is the Landesbeauftragte für den Datenschutz und die Informationsfreiheit
Baden-Württemberg, Lautenschlagerstraße 20, 70173 Stuttgart, Germany.

## 13. Automated decisions

No automated decision-making, including profiling, under Art. 22 GDPR takes place.

## 14. Changes

This notice is updated when the website, its providers or the processing described here
change.

---

*Version: 1 January 2027*
