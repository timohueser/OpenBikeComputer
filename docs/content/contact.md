---
title: Contact
description: Write to the maker of OpenBikeComputer.
---

# Contact

Write to the maker of OpenBikeComputer. The answer comes by e-mail.

<div class="contact">
  <form id="contact-form" action="https://contact.openbikecomputer.com/" method="post">
    <label for="contact-name">Name</label>
    <input id="contact-name" name="name" type="text" autocomplete="name" required maxlength="100">
    <label for="contact-email">E-mail address</label>
    <input id="contact-email" name="email" type="email" autocomplete="email" required maxlength="200">
    <label for="contact-message">Message</label>
    <textarea id="contact-message" name="message" rows="8" required maxlength="5000"></textarea>
    <!-- No person sees this field. A program that fills in every field fills it too, and its message is dropped. -->
    <div class="contact-trap" aria-hidden="true">
      <label for="contact-website">Website</label>
      <input id="contact-website" name="website" type="text" tabindex="-1" autocomplete="off">
    </div>
    <button type="submit">Send</button>
    <p id="contact-status" role="status"></p>
  </form>
</div>

The form sends your name, your e-mail address and your message as an e-mail to the person
named in the [Impressum](../impressum/). The
[privacy notice](../privacy/#11-contact-by-e-mail-and-contact-form) says what happens with them.

<style>
.contact form { display: grid; gap: 6px; max-width: 520px; margin: 26px 0 30px; }
.contact label { margin-top: 12px; font-size: 14.5px; font-weight: 650; }
.contact input, .contact textarea {
  width: 100%; padding: 10px 12px; border: 1px solid var(--line-strong); border-radius: 8px;
  background: var(--panel); color: var(--ink); font: inherit; font-size: 16.5px;
}
.contact textarea { resize: vertical; min-height: 9em; line-height: 1.5; }
.contact button {
  justify-self: start; min-height: 46px; margin-top: 16px; padding: 11px 24px; border: 0; border-radius: 11px;
  background: var(--amber); color: var(--on-amber); font: inherit; font-size: 15px; font-weight: 600; cursor: pointer;
  transition: background .15s ease;
}
.contact button:hover { background: color-mix(in srgb, var(--amber) 86%, var(--panel)); }
.contact button:disabled { opacity: .55; cursor: default; }
.contact #contact-status { min-height: 1.6em; margin: 8px 0 0; color: var(--ink-soft); font-size: 15px; }
.contact-trap { position: absolute; left: -9999px; }
</style>

<script>
(function () {
  var form = document.getElementById('contact-form'), status = document.getElementById('contact-status');
  var button = form.querySelector('button');
  form.addEventListener('submit', function (event) {
    event.preventDefault();
    button.disabled = true;
    status.textContent = 'Sending…';
    fetch(form.action, { method: 'POST', body: new URLSearchParams(new FormData(form)) })
      .then(function (response) {
        return response.text().then(function (text) {
          if (response.ok) form.reset();
          status.textContent = text;
        });
      })
      .catch(function () {
        status.textContent = 'The message could not be sent. Check your connection, or write an e-mail to the address in the Impressum.';
      })
      .then(function () { button.disabled = false; });
  });
})();
</script>
