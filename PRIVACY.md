# Kabuk privacy policy

Last updated: 30 December 2026

Kabuk is a desktop shell for Windows made by Milvasoft. This page says what Kabuk does with your data. In short: **Kabuk collects nothing, has no accounts and sends nothing about you anywhere.** Everything it knows stays on your computer.

## What stays on your computer

To do its work Kabuk reads, on your computer only:

- your windows (their titles, programs and places), to arrange them and show them on its bar;
- your apps, pinned apps, jump lists and browser bookmarks, for its bar and its launcher's search;
- how many notifications you have, for its bar;
- what is playing, the volume, the battery, the network and the processor and memory use, for its bar;
- what is on your screen, and the microphone and the computer's sound if you turn them on, only while you take a screenshot or make a recording. Text, codes and colours in a picture are read on your computer. Screenshots and recordings are saved in your Pictures and Videos folders, or the folders you choose;
- the last few characters you type, only if you turn text expansion on (it is off at first), to find your abbreviations. They stay in memory and are never saved, logged or sent. Before it expands one, Kabuk asks the program in front whether you are in a password field, and does nothing if you are. A snippet with the clipboard in it reads the clipboard's text. If you ask for it, espanso's snippet files are read too.

It writes its settings (`%APPDATA%\kabuk\kabuk.toml`), its state and its logs (`%LOCALAPPDATA%\kabuk`) to your computer. The bar's drawer keeps the list of the files dropped on it there, and a copy of what has no file of its own (a picture dragged from a browser) until a day after it left the drawer. The logs say what Kabuk did, for finding faults; they stay on your computer and are never sent. While Kabuk runs it may set Windows' cursors, screen saver, wallpaper and colours to follow its look (each can be turned off in its settings), and puts them back when it exits.

## When Kabuk uses the internet

Kabuk goes on the internet by itself for one thing, looking for its own updates, which you can turn off. Everything else happens only when you ask for it:

- **Check for updates** (the copy from GitHub; not the copy from the Microsoft Store, which the Store updates): once a day, and when you press the button in Settings › About, Kabuk asks GitHub (`api.github.com`) for its latest release. "Look for updates automatically" in Settings › About turns the daily one off. With "Install updates automatically" on (it is off by default), Kabuk also downloads the new setup from GitHub and runs it while you are away. Otherwise it downloads nothing: when there is a newer version it asks you, and opens its download page if you say so. Nothing about you is sent; GitHub sees the request as it sees any visit (see GitHub's privacy statement).
- **Plugins:** when you click "Show plugins" in Settings › Plugins, Kabuk reads its plugin list from its GitHub repository (`raw.githubusercontent.com`); when you install or update a plugin, it downloads that plugin's file from GitHub. Nothing about you is sent. A plugin is a program of its own, with its own privacy terms (the file manager's are rustyfiles').
- **Create** (making a wallpaper with an AI model): only if you connect a provider yourself. With Claude (Anthropic) or OpenAI, the text you write is sent to that provider with your own API key, under that provider's privacy policy. Your key is kept in Windows' Credential Manager on your computer and is removed when you disconnect. With Ollama, everything stays on your computer.
- **A screenshot you send:** only when you click it. "Search with Bing" and "Ask Copilot" hand the picture to Microsoft, under Microsoft's privacy statement; "Share" gives it to the app you pick.

Kabuk has no analytics, no telemetry, no advertising and no tracking.

## The Microsoft Store

If you installed Kabuk from the Microsoft Store, Microsoft handles the install, the updates and any data the Store itself collects, under Microsoft's privacy statement. Kabuk gets nothing from it.

## Children

Kabuk collects no data from anyone, children included.

## Changes and contact

If this policy changes, the new one is published here with its date. Questions: open an issue at <https://github.com/Milvasoft/kabuk/issues>.
