# Connecting Outlook and Gmail

maia needs its own registration with Google and Microsoft before you can sign in.
You do this once per provider. You can set up only one of them.

You end up with three values to put in maia's secrets file:

- Google client ID
- Google client secret
- Microsoft client ID

Do not commit them or paste them in a chat.

## 1. Update maia

Rebuild the host so that both the server and the desktop app are new. If your
NixOS configuration takes maia from GitHub, push first and update that input.

The server updates its database when it starts, and saves a copy in `snapshots/`
beside it. An older server cannot open the updated database.

## 2. Google

Sign in to the browser with the Gmail account you want in maia.

1. Open <https://console.cloud.google.com/auth/overview/personal> and follow it to
   create a project with the user type **Personal**.
   - Only the account that creates it can sign in. For several Gmail accounts,
     choose **External** instead, then **Audience > Publish app**. Left in
     "Testing", sign-ins end after 7 days. Published, Google shows an "unverified
     app" warning that you can continue past.
   - The choice between Personal and External cannot be changed later.
2. In that project, open **APIs & Services > Library** and enable:
   - **Gmail API**
   - **Google Calendar API**
3. Open **Google Auth Platform > Clients** and create a client of type
   **Desktop app**, unless step 1 already made one.
4. Copy the **client ID**, which ends in `.apps.googleusercontent.com`, and the
   **client secret**. Google shows the whole secret only once. If you lose it, add a
   new one to the same client.

A desktop client needs no redirect address.

## 3. Microsoft

1. Open <https://entra.microsoft.com> and go to **Entra ID > App registrations >
   New registration**.
   - Microsoft requires a directory, even for a personal account. If it says you
     have none, create a free Azure account first. That makes a "Default Directory".
2. Fill in:
   - **Name:** maia
   - **Supported account types:** **Any Entra ID Tenant + Personal Microsoft
     accounts**. "Personal accounts only" does not work with maia.
3. Press **Register**, and copy the **Application (client) ID** from the Overview page.
   Not the Object ID or the Directory ID, which look the same.
4. Go to **Manage > Authentication > Add Redirect URI > Mobile and desktop
   applications**. Under **Custom redirect URIs** enter exactly this, then press
   **Configure**:

   ```
   http://localhost/accounts/callback
   ```

   Leave out the port: Microsoft ignores it for `localhost`.

Do not create a client secret. You do not need to add API permissions either: maia
asks for them when you sign in.

## 4. Connect

On the computer the maia server runs on:

1. Add the values you have to `~/.config/maia/secrets.json`, then run
   `sudo systemctl restart maia` and reopen the desktop app:

   ```json
   "mail": {
     "google": { "client_id": "....apps.googleusercontent.com", "client_secret": "..." },
     "microsoft": { "client_id": "1a2b3c4d-..." }
   }
   ```
2. In the desktop app, open **Settings > Mail accounts** and press **Connect Google** or **Connect Outlook**. Your browser opens.
3. Sign in and accept **every** permission. Google lets you untick them one by one, and
   maia cannot work with only some.
4. The browser says "Connected", and the account appears in maia.

maia reads, tags and deletes mail, writes drafts, and reads your calendar. Google's
mail permission also covers sending, but maia has no code that sends.

## If it does not work

| You see | Do this |
|---|---|
| Google: `redirect_uri_mismatch` | Check that the client type is "Desktop app". If it is, maia has to change: Google does not document the address maia uses |
| Google: `client_user_mismatch` | A Personal project only accepts the account that created it |
| "Did not say which account this is. Is its API turned on?" | Enable the Gmail API (step 2.2), wait a few minutes and connect again |
| Microsoft: the redirect URI does not match | Compare it with step 3.4, letter by letter, and check that it is under "Mobile and desktop applications" |
| Microsoft: "userAudience" or "not enabled for consumers" | The account type is wrong (step 3.2) |
| Microsoft: "Need admin approval" | A work or school account: its administrator has to allow maia |
| The sign-in has expired | You have 10 minutes. Press Connect again |
| An account says "Signed out" | Google or Microsoft ended the access, for example after a password change. Press Reconnect |

To take access away, press **Disconnect** in maia. You can also remove it at
<https://myaccount.google.com/connections> or <https://account.live.com/consent/Manage>.

## Once, after the December 2026 update: try the calendar with the phone

Events can now be changed on the desktop, which has not been tried with a real phone.

1. Sync the phone.
2. On the desktop, rename one event and delete another.
3. Sync the phone again. Both changes should be on the phone, and still on the desktop.
