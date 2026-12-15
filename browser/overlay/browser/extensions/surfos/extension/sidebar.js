/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at mozilla.org/MPL/2.0/. */

const ORIGIN = "http://127.0.0.1:8080/";
const KEY = "aibotEnabled";

function show(enabled) {
  document.getElementById("gate").hidden = enabled;
  const frame = document.getElementById("bot");
  if (enabled) {
    frame.hidden = false;
    if (frame.src !== ORIGIN) {
      frame.src = ORIGIN;
    }
  } else {
    frame.hidden = true;
    frame.src = "about:blank";
  }
}

document.getElementById("enable").addEventListener("change", (event) => {
  const enabled = event.target.checked === true;
  browser.storage.local.set({ [KEY]: enabled });
  show(enabled);
});

browser.storage.local.get(KEY).then((data) => {
  const enabled = data[KEY] === true;
  document.getElementById("enable").checked = enabled;
  show(enabled);
});
