# Demo script — IIUC Live Campus Map (5 minutes)

For the CSE-3634 submission demo. Assumes the app is running locally
(client `http://localhost:3003`, server `http://localhost:4003` — see
README “Setup”). You need **two accounts**: an admin and a student.
Tip: open the student view in a second browser/incognito window.

## 0. Visitor view (30 s)
1. Open `/` — calm home: “Find a place / Share your location / Made for IIUC students”, important places preview (library, mosque…), **Open map** + **Sign in**.
2. Point out: no admin tools, no counts, no technical chips for visitors.

## 1. Request an account (45 s)
3. **Request account** → register a test student (e.g. `demo-student@iiuc.ac.bd`).
4. “An administrator approves new accounts” — try signing in: you get a pending message, not the app.

## 2. Admin approves (45 s)
5. Log in as admin → you land on the **admin dashboard, pending approvals first** (the new request is at the top with **Approve / Reject** inline).
6. Approve → toast confirms. (Optional show: Users list now marks test accounts with a “Test” badge; Places is a table, not 183 cards.)

## 3. Student finds a place (60 s)
7. Log in as the student → **Dashboard**: greeting, “Share my location” status, quick actions, Important places.
8. **Open map** (`/map`): search **“library”** → results are real named places; click **Central Library** → detail panel shows name/category/distance, **Directions**, Nearby and Save (favourite). Toggle **Layers** (buildings/roads/POIs, base map choice incl. satellite) from the Layers button.
9. Theme toggle (topbar): Light / Dark / System — try switching; the map base switches with it and your place stays put.
10. (Optional) **3D Map**: opens in 3D, search “mosque”, select it — detail card appears.

## 4. Share live location (90 s)
11. Student: **Share location** (top-right of the map, or Live Location page) → audience **Students & teachers**, 30 minutes → consent tick → **Start sharing**. Status pill turns green: “Students & teachers can see you until 5:02 PM”.
12. Second window (incognito, logged in as admin or another student): **Live now** list shows the student; click their name → map flies to the green marker (works even outside campus — zoom out to see).
13. Student taps **Pause** → marker disappears for the viewer. **Resume** → it returns. **Stop** → gone everywhere.

## 5. Approve/curate as admin (60 s)
14. Admin → **Users** (row menu ⋯: role, activate/deactivate, reset password, delete — your own row is protected).
15. Admin → **Places**: paginated table, bulk select (hide/show/verify/delete), “Not in directory” quick filter shows unnamed geometry that still draws on the map but is not listed for students; edit form has a click-map coordinate picker.
16. Admin → **Logs**: human sentences (“Administrator approved user … · 2m ago”), details expandable. **Site settings**: grouped “Save all changes”.

## Closing line
“One calm app per role: visitors browse places, students find and share, admins approve and curate — one database, one design system, works locally on ports 3003/4003 and deployed via GitHub Pages + the Rust backend.”
