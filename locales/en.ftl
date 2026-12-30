## Kabuk — English

## Command line

cli-usage =
    Usage:
      kabuk                   Starts Kabuk
      kabuk --restore         Emergency restore: stops Kabuk, shows hidden windows and brings the taskbar back
      kabuk --install         Installs Kabuk for you (no administrator rights needed)
      kabuk --uninstall       Undoes everything and removes Kabuk; your settings stay
      kabuk --startup on|off  Starts Kabuk when you sign in, or not
      kabuk --version         Prints which Kabuk this is
      kabuk msg <command>     Sends a command to the running Kabuk:
                                workspace <1-9|next|prev>, move-to <1-9>,
                                focus <left|down|up|right>, move <left|down|up|right>,
                                float <toggle|on|off>, close, scratchpad <toggle|send>,
                                group <toggle|next>, layout <dwindle|master|floating|tiling|cycle>,
                                dropdown, desktop, launcher, overview, apps, keys, saver, tray,
                                capture [3|5|10], record, extract-text, pick-color,
                                panel <quick|network|calendar|volume>, profile <name>,
                                desktops <save|open|delete> <name>, desktops list, drawer <file>, reload,
                                query <state|windows|monitors|tray>, quiet <on|off|toggle>, restore
    Options:
      --state-dir <folder>    Folder for the state file and logs
      --config <file>         Configuration file
cli-version = Kabuk { $value }
cli-error-unknown = Unknown argument: { $arg }
cli-error-missing-value = { $flag } needs a value.
cli-error-bad-value = Invalid value for { $flag }: { $value }
cli-error-not-with-restore = { $flag } cannot be used with --restore.
cli-error-not-with-msg = { $flag } cannot be used with msg.
cli-error-not-with-setup = { $flag } cannot be used with --install, --uninstall or --startup.
cli-msg-empty = A command is needed.
cli-msg-unknown = Unknown command: { $command }
cli-msg-bad-args = Wrong arguments for { $command }.
cli-msg-not-running = Kabuk is not running.
cli-msg-unreadable = Kabuk's answer could not be read.
ipc-error-no-wm = The window manager is off.
ipc-error-no-bar = The bar is off.
ipc-error-bad-request = The command was not understood.
ipc-error-no-file = The file was not found.
cli-error-debug-unavailable = { $flag } is only available in the test build.
cli-restore-done =
    { $windows ->
        [0] Restored. There were no hidden windows.
        [one] Restored: 1 window shown.
       *[other] Restored: { $windows } windows shown.
    }
cli-restore-state-unreadable = The state file could not be read ({ $path }). The taskbar was shown anyway; hidden windows could not be found.

## Startup

startup-failed-title = Kabuk could not start
startup-failed-state = The state file cannot be written: { $path }. Kabuk closed without hiding any window.

## Watchdog

watchdog-gave-up-title = Kabuk stopped
watchdog-gave-up-body =
    Kabuk crashed { $count } times within { $seconds } seconds and will not be restarted. Hidden windows and the taskbar were brought back.

    Details: { $log }

    Kabuk starts again from the Start menu (Kabuk).

## Dates, times and numbers
## Day and month names come from locales/design (the design page).

date-short = { $weekday } { $day } { $month }
decimal-separator = {"."}
# How text expansion writes a date and a time without a format of their own (strftime).
expansion-date = %Y-%m-%d
expansion-time = %H:%M

## Bar

bar-net-rate = { $value } MB/s
bar-percent = { $value }%
# The battery's time left in the quick settings panel (DECISIONS D88).
qs-hours-minutes = { $hours } h { $minutes } min
bar-ram = { $value }G
bar-temp = { $value }°
bar-tray-more = +{ $value }
# The drawer's panel (DECISIONS D112).
drawer-empty = Drop files here
drawer-paste = or paste a picture with Ctrl+V
# The name of a pasted picture's file.
drawer-pasted = Picture { $time }
drawer-all = Drag all ({ $count })
drawer-clear = Empty

## Konsol names its first workspaces like tmux windows (from the design page's CSS).

konsol-ws-1 = :code
konsol-ws-2 = :web
konsol-ws-3 = :term
konsol-ws-4 = :docs
konsol-ws-5 = :chat
konsol-ws-6 = :misc
## A workspace the user named, in Konsol's way (PLAN M19 U20).
konsol-ws-named = :{ $name }

## Launcher

launcher-kind-window = Window
launcher-window-where = { $workspace }, Monitor { $monitor }
launcher-restart = Restart
launcher-shutdown = Shut down
launcher-settings = Kabuk settings
launcher-capture = New screenshot
launcher-capture-3 = New screenshot in 3 seconds
launcher-capture-5 = New screenshot in 5 seconds
launcher-capture-10 = New screenshot in 10 seconds
launcher-record = New screen recording
launcher-extract-text = Extract text from the screen
launcher-pick-color = Pick a colour from the screen
power-sign-out = Sign out
power-sleep = Sleep
vol-mixer = Open volume mixer
vol-apps = Volume mixer
vol-settings = Sound settings
vol-troubleshoot = Troubleshoot sound problems
clock-adjust = Adjust date and time
notif-focus = Do not disturb
notif-quiet-on = Hold Kabuk's notices back
notif-quiet-off = Show Kabuk's notices again
stats-task-manager = Task Manager
stats-resource-monitor = Resource Monitor
net-troubleshoot = Troubleshoot network problems
app-pin = Pin to the bar
app-unpin = Unpin from the bar
app-float-rule = Always open floating
app-float-rule-off = Stop opening floating
app-ws-rule = Always open on workspace { $value }
app-ws-rule-off = Stop opening on workspace { $value }
app-close = Close window
app-close-all = Close all windows
app-recent = Recent
app-pinned = Pinned
app-frequent = Frequent
app-tasks = Tasks

## App grid (every app on pages, as macOS's Launchpad)

grid-search = Search
grid-empty = No app matches
grid-done = Done
lp-grid = All apps
lp-grid-title = All apps
media-nothing = Nothing plays
k-profile = Layout profile
k-profile-open = Open the { $value } layout
pf = Layout profiles
pf-h = Your programs over monitors and workspaces, saved from the windows open now and opened again in one go (also from the launcher)
pf-count = { $value } programs
pf-open = Open
pf-none = No layout profiles yet
pf-name = Profile name
pf-name-ph = Coding, Meeting…
pf-save = Save the layout now
pf-name-missing = Give the profile a name first
pf-empty = No window to save: Kabuk is not running, or no program is open
pf-not-running = Kabuk is not running
pf-opened = Opening; programs not open yet start and take their places
k-desktop = Saved desktop
k-desktop-open = Open the { $value } desktop
k-plugin = Plugin
dk = Saved desktops
dk-desc = Save what is on screen and bring it back later as it was: each program with the arguments it was started with, in its folder, on its monitor and workspace; a browser at the address it was showing, with its profile; File Explorer at its folder.
dk-count = { $value } windows
dk-none = No saved desktops yet
dk-name = Desktop name
dk-name-ph = Work, Evening…
dk-save = Save what is on screen
dk-again = Always start the programs again
dk-again-h = Off: a window showing the same thing already goes to its place and nothing is started twice
dk-note = A browser window comes back at the tab it is showing, not with its other tabs. The windows are read only when you save.
dk-empty = No window to save: no program is open, or Kabuk could not write the file
dk-opened = Opening; programs start one by one and take their places
nav-desktops = Saved desktops
nav-plugins = Plugins
pl-desc = Small programs that add new things to Kabuk. Install the ones you want, remove the ones you do not.
pl-none = You have no plugins yet
pl-catalog = More plugins and updates
pl-catalog-h = The list comes from Kabuk's GitHub page; nothing goes online until you ask. Every file is checked before it is installed.
pl-catalog-btn = Show plugins
pl-install = Install
pl-update = Update to { $value }
pl-open = Open
pl-source = Source code
pl-installed = Installed version { $value }
pl-available = Version { $value }
pl-theme = Its colours and look match Kabuk
pl-license = Licence { $value }
pl-not-for-pc = No version for this PC's processor
pl-progress = Downloading: { $value }
pl-error = That did not work: { $value }
pl-empty = There are no plugins in the list now
pl-looking = Looking…
pl-catalog-more = See the list
pl-step1 = See the list
pl-step2 = Install one you like
pl-step3 = Use it right away
pl-state-on = Installed
pl-state-update = New version
pl-use = How do I open it?
pl-use-launcher = Open the launcher, type “{ $value }” and press Enter.
pl-use-folders = Your folders and this shortcut open here.
pl-use-folders-off = Turn on the switch below and this shortcut opens here too.
pl-default = Open folders with it
pl-default-h = Win+E and every folder open here. Turned off, they go back to File Explorer.
pl-remove-q = Remove { $value }?
pl-remove-default = Folders will open in File Explorer again.
pl-store = Not in the Microsoft Store version: the Store keeps apps from downloading and installing programs from elsewhere. The version on GitHub has it.
ipc-error-desktop-empty = There is no window to save.
ipc-error-desktop-not-found = There is no saved desktop by that name.
ipc-error-desktop-not-saved = The saved desktops could not be written to the settings file.
notify-desktop-missing = A saved desktop did not fully come back
notify-desktop-missing-s = { $value ->
    [one] One program could not be opened; the rest are open.
   *[other] { $value } programs could not be opened; the rest are open.
}
th = Theme file
th-h = Your theme, colours, bar, cursors and gallery wallpaper in one file to share; a theme file never changes shortcuts, rules or programs
th-export = Export…
th-import = Import…
th-files = Kabuk theme
th-exported = Saved: { $value }
th-imported = Theme applied: { $value }
th-failed = This file is not a Kabuk theme this Kabuk can read
th-unreadable = The theme file could not be read: { $value }
th-not-saved = The theme file could not be saved: { $value }
set-file-not-written = kabuk.toml could not be written: { $value }
set-io-missing = the file is not there
set-io-denied = Windows does not let Kabuk open it
set-io-not-text = it is not a text file
dd = Drop-down terminal
dd-h = It drops down from the top of the monitor and hides again with its shortcut, over every workspace
dd-command = Program
dd-command-h = With its arguments; empty: Windows Terminal, else PowerShell
dd-command-ph = Windows Terminal
dd-height = Height
set-key-dropdown = Drop-down terminal
hc = Hot corners
hc-h = Push the mouse into a corner of the screen to do something; a corner between two monitors does nothing
hc-top-left = Top left
hc-top-right = Top right
hc-bottom-left = Bottom left
hc-bottom-right = Bottom right
hc-none = Nothing
hc-app-grid = All apps
hc-overview = Every workspace (overview)
hc-launcher = Launcher
hc-saver = Screen saver
hc-saver-h = Starts the screen saver at once, or turns the displays off when none is chosen; only while Kabuk runs
set-saver-corner = Start from a corner
set-saver-corner-on = Pushing the mouse into the { $value } corner starts it at once; only while Kabuk runs
set-saver-corner-off = No corner starts it. The corner chosen here starts it when the mouse is pushed into it, only while Kabuk runs
gs = Touchpad gestures
gs-h = Swipe with three or four fingers on a precision touchpad; first set Windows' own gestures for as many fingers to "Nothing", or both happen
gs-on = Swipes
gs-on-h = Off by default
gs-fingers = Fingers
gs-left = Swipe left
gs-right = Swipe right
gs-up = Swipe up
gs-down = Swipe down
gs-next = Next workspace
gs-previous = Previous workspace
gs-windows = Windows' touchpad settings
lp-grid-h = Apps you hid with the − badge; hold an app on the grid, or right-click it, to move or hide apps
lp-grid-none = No hidden apps
lp-grid-show = Show
lp-grid-reset = Back to alphabetical order
grid-edit-h = Drag an app to move it · − hides it · Settings › Launcher shows it again

## Gallery (DECISIONS D58): each design's name and words

gal-walls-live = Gallery · live wallpapers
gal-walls-still = Gallery · still wallpapers
gal-savers-live = Gallery · live screen savers
gal-savers-still = Gallery · still screen savers
gal-still-saver-h = A still picture that slowly drifts and breathes, so nothing burns in
gal-walls-as-savers = Gallery · live wallpapers as screen savers
gal-wall-saver-h = Brighter than the screen savers: not for OLED screens
gal-wall-live-aurora-shore = Aurora shore
gal-wall-live-aurora-shore-h = Northern lights over a still lake
gal-wall-live-contour-breath = Contour breath
gal-wall-live-contour-breath-h = A dark map whose hills slowly breathe
gal-wall-live-ink-bloom = Ink bloom
gal-wall-live-ink-bloom-h = Indigo ink unfurling in still water
gal-wall-live-leaf-shallows = Leaf shallows
gal-wall-live-leaf-shallows-h = Sunlight weaving over a sea floor
gal-wall-live-milva-desk = Milva circuit board
gal-wall-live-milva-desk-h = The Milvasoft eye on a quiet board
gal-wall-live-milva-desk-2 = Milva relief
gal-wall-live-milva-desk-2-h = The Milvasoft eye in graphite, a warm light circling
gal-wall-live-milva-desk-3 = Milva constellation
gal-wall-live-milva-desk-3-h = The Milvasoft eye drawn in gold stars on a night sky
gal-wall-live-milva-desk-4 = Milva liquid gold
gal-wall-live-milva-desk-4-h = The Milvasoft eye in molten gold, ink rings drifting out
gal-wall-live-milva-desk-5 = Milva beacon
gal-wall-live-milva-desk-5-h = The Milvasoft eye as a lighthouse over a night sea
gal-wall-live-milva-desk-6 = Milva Bauhaus
gal-wall-live-milva-desk-6-h = The Milvasoft eye in a flat poster of yellow and graphite
gal-wall-live-paper-dunes = Paper dunes
gal-wall-live-paper-dunes-h = Cut-paper dunes under a drifting sun
gal-wall-live-quiet-orrery = Quiet orrery
gal-wall-live-quiet-orrery-h = Minimal planets on tilted orbits
gal-wall-live-rain-glass-city = Rain on the glass
gal-wall-live-rain-glass-city-h = A night city blurred behind raindrops
gal-wall-live-seigaiha-tide = Seigaiha tide
gal-wall-live-seigaiha-tide-h = Japanese wave scales rippling in indigo
gal-wall-live-silk-loom = Silk loom
gal-wall-live-silk-loom-h = Satin ribbons weaving over and under
gal-wall-live-velvet-mesh = Velvet mesh
gal-wall-live-velvet-mesh-h = Soft pools of colour folding into each other
gal-wall-live-iznik-glaze = Iznik glaze
gal-wall-live-iznik-glaze-h = Ottoman tiles turning slowly under a glaze of light
gal-wall-live-ebru-flow = Ebru flow
gal-wall-live-ebru-flow-h = Marbled inks combed into waves that slowly drift
gal-wall-live-chrome-drift = Chrome drift
gal-wall-live-chrome-drift-h = Drops of liquid metal merging and parting
gal-wall-live-riso-drift = Riso drift
gal-wall-live-riso-drift-h = A two-ink halftone print of sun and hills, slowly shifting
gal-wall-live-paper-pleats = Paper pleats
gal-wall-live-paper-pleats-h = Curved paper folds breathing under a soft lamp
gal-wall-live-pine-mist = Pine mist
gal-wall-live-pine-mist-h = Pine ridges fading into drifting dawn mist
gal-wall-live-cloud-sea = Cloud sea
gal-wall-live-cloud-sea-h = Rolling clouds at dawn, seen from a summit
gal-wall-live-obsidian-seams = Obsidian seams
gal-wall-live-obsidian-seams-h = Volcanic glass with slowly glowing seams
gal-wall-live-wheat-wind = Wheat wind
gal-wall-live-wheat-wind-h = Slow gusts rolling over a golden wheat field
gal-wall-live-desert-night = Desert night
gal-wall-live-desert-night-h = Moonlit dunes under the slowly turning Milky Way
gal-wall-still-agate-slice = Agate slice
gal-wall-still-agate-slice-h = A polished blue agate on slate
gal-wall-still-bauhaus-afternoon = Bauhaus afternoon
gal-wall-still-bauhaus-afternoon-h = A printed Bauhaus poster on cream paper
gal-wall-still-clay-cairn = Clay cairn
gal-wall-still-clay-cairn-h = Pastel clay stones in balance
gal-wall-still-ginkgo-lines = Ginkgo in gold
gal-wall-still-ginkgo-lines-h = Gold line art on forest green
gal-wall-still-isometric-isle = Isometric isle
gal-wall-still-isometric-isle-h = A tiny cube-world island, floating
gal-wall-still-light-ribbon = Light ribbons
gal-wall-still-light-ribbon-h = Translucent ribbons of violet light
gal-wall-still-low-poly-dusk = Low poly dusk
gal-wall-still-low-poly-dusk-h = Faceted mountains at sunset
gal-wall-still-paper-hills-morning = Paper hills
gal-wall-still-paper-hills-morning-h = A misty morning valley of cut paper
gal-wall-still-riso-ringed-planet = Riso planet
gal-wall-still-riso-ringed-planet-h = A ringed planet in two-ink risograph
gal-wall-still-rose-silk-folds = Rose silk
gal-wall-still-rose-silk-folds-h = Rose and wine silk in deep folds
gal-saver-live-abyssal-jellies = Abyssal jellies
gal-saver-live-abyssal-jellies-h = Glowing jellyfish rising in the deep
gal-saver-live-comet-calligraphy = Comet calligraphy
gal-saver-live-comet-calligraphy-h = A comet writing slow cursive loops
gal-saver-live-firefly-meadow = Fireflies over the meadow
gal-saver-live-firefly-meadow-h = Fireflies flashing above dark hills
gal-saver-live-frost-bloom = Frost bloom
gal-saver-live-frost-bloom-h = Snow crystals growing and melting
gal-saver-live-light-petals = Falling light petals
gal-saver-live-light-petals-h = Cherry petals of soft pink light
gal-saver-live-neon-rosettes = Neon rosettes
gal-saver-live-neon-rosettes-h = A neon pen drawing rose curves
gal-saver-live-night-rain-pond = Night rain on the pond
gal-saver-live-night-rain-pond-h = Raindrops ringing a moonlit pond
gal-saver-live-quiet-orrery = Quiet orrery
gal-saver-live-quiet-orrery-h = Planets circling a breathing sun
gal-saver-live-smoke-rings = Smoke rings of light
gal-saver-live-smoke-rings-h = Luminous rings rising and fraying
gal-saver-live-wireframe-galaxy = Wireframe galaxy
gal-saver-live-wireframe-galaxy-h = A mesh spiral galaxy turning slowly
gal-saver-still-celestial-chart = Celestial chart
gal-saver-still-celestial-chart-h = An old star map drawn in light
gal-saver-still-dandelion-clock = Dandelion clock
gal-saver-still-dandelion-clock-h = A seed head with seeds sailing away
gal-saver-still-deep-sea-jellyfish = Deep-sea jellyfish
gal-saver-still-deep-sea-jellyfish-h = A glassy jellyfish lit from within
gal-saver-still-ember-enso = Ember enso
gal-saver-still-ember-enso-h = A single vermilion brush circle
gal-saver-still-kintsugi-bowl = Kintsugi bowl
gal-saver-still-kintsugi-bowl-h = A black bowl mended with gold
gal-saver-still-light-painted-spiral = Light-painted spiral
gal-saver-still-light-painted-spiral-h = Coloured lights swung in a spiral
gal-saver-still-moon-on-still-water = Moon on still water
gal-saver-still-moon-on-still-water-h = A crescent over a calm silver sea
gal-saver-still-neon-arcade = Neon arcade
gal-saver-still-neon-arcade-h = Neon arches mirrored in a wet floor
gal-saver-still-ringed-planet-nightside = Ringed planet, night side
gal-saver-still-ringed-planet-nightside-h = A gas giant lit from behind
gal-saver-still-three-fireflies = Three fireflies
gal-saver-still-three-fireflies-h = A long exposure of three flights

## Notices

notify-missed = { $value } notices held back during game mode
launcher-calc = { $query } = { $value }

## Settings app (what the design page does not word)

set-pick-images = Images
set-pick-folder = Choose a folder
set-refused = This value can't be saved
set-px = { $value } px
set-remove = Remove
set-add = Add
set-cancel = Cancel
mod-taskbar = Apps
mod-app-grid = All apps button
set-bg = Background
set-bg-h = What lies behind the bar over the wallpaper
set-bg-solid = Solid
set-bg-blur = Blurred
set-bg-off = None
set-height = Height
set-height-h = The bar's thickness
set-height-default = Theme's own: { $value } px
set-dock-autohide = Hide the dock
set-dock-autohide-h = Shows when the pointer reaches its edge; separately from the bar
set-dock-over = Dock over the windows
set-dock-over-h = On, windows use the whole screen and the dock lies over them; off, it pushes them
set-tray-shown = Tray icons on the bar
set-tray-shown-h = The rest open from the overflow button
set-rule-exe = Program
set-rule-exe-ph = e.g. Discord.exe
set-rule-float = Floating
set-rule-ignore = Ignore, never tile
set-rule-workspace = Workspace { $value }
set-rule-monitor = Monitor { $value }
set-rule-monitor-main = Monitor { $value } (main)
set-rule-monitor-away = Monitor { $value } (not connected)
set-rule-min-width = at least { $value } px
set-rule-no-grab = Keeps its own Alt + click
set-rule-none = No rules of your own yet
set-edit = Edit
set-save = Save
set-refused-by-rule = Your rule for { $value }
set-rule-match = Which windows
set-rule-match-h = Every field you fill in must match; plain text is found anywhere in the name, in either case
set-rule-class = Window class
set-rule-class-ph = e.g. Chrome_WidgetWin_1
set-rule-title = Title
set-rule-title-ph = e.g. Picture-in-picture
set-rule-regex = Regular expressions
set-rule-regex-h = The fields are read as regular expressions, not plain text
set-rule-do = What happens
set-rule-do-h = At least one thing
set-rule-float-h = They float instead of tiling
set-rule-ignore-h = Kabuk leaves them alone
set-rule-no-grab-h = Alt + clicks reach the program; Kabuk does not grab its windows
set-rule-ws = Workspace
set-rule-ws-h = They open on this workspace
set-rule-mon = Monitor
set-rule-mon-h = They open on this monitor, numbered as Windows numbers them
set-rule-min = Minimum width
set-rule-min-h = Tiled, they get at least this many pixels
set-rule-place = Placement
set-rule-place-h = Where they go on the monitor while floating
set-rule-place-left = Left
set-rule-place-right = Right
set-rule-place-top = Top
set-rule-place-bottom = Bottom
set-rule-place-center = Centre
set-rule-any = Any
set-rule-range = A whole number, { $value }
set-rule-need-match = Fill in a program, a class or a title
set-rule-need-action = Choose at least one thing to happen
set-rule-pick-wait = Looking for the open windows…
set-rule-pick-none = No window is open
set-game-note = Kabuk never injects code into games and installs no global hooks; anti-cheat systems see an ordinary window.
set-src-windows = Open windows
set-src-apps = Apps
set-src-recent = Recent files
set-src-files = Files in indexed folders
set-src-bookmarks = Bookmarks
set-src-commands = Commands
set-src-calculator = Calculator
set-folder-add = Add folder
set-key-launcher = Open launcher
set-key-workspace = Go to workspace (with 1…9)
set-key-move-to-workspace = Move window to workspace (with 1…9)
set-key-focus-left = Focus left
set-key-focus-down = Focus down
set-key-focus-up = Focus up
set-key-focus-right = Focus right
set-key-move-left = Move window left
set-key-move-down = Move window down
set-key-move-up = Move window up
set-key-move-right = Move window right
set-key-toggle-float = Float or tile window
set-key-close-window = Close window
set-key-cycle-layout = Switch layout
set-key-toggle-scratchpad = Show or hide the hidden workspace
set-key-to-scratchpad = Send the window to the hidden workspace
set-key-toggle-group = Make a tabbed group / break it up
set-key-next-tab = Next tab of the group
set-key-overview = Overview of every workspace
set-key-capture = Take a screenshot
set-key-record = Record the screen
set-key-extract-text = Extract text from the screen
set-key-start-saver = Start the screen saver now
set-key-keys-card = Show the shortcut card
set-key-focus-bar = Put the keyboard on the bar's tray
set-key-quick-settings = Quick settings (in games too)
keys-title = Shortcuts
keys-title-h = Kabuk's main shortcuts, as you set them
keys-welcome = Welcome to Kabuk
keys-welcome-h = Your windows tile by themselves. These shortcuts are all you need to start.
keys-foot = Any key or click closes the card · Settings › Shortcuts changes them, this card's too
keys-g-windows = Windows
keys-g-workspaces = Workspaces
keys-g-kabuk = Kabuk
keys-focus = Move the focus
keys-move = Move the window
keys-workspace = Go to a workspace
keys-move-to = Send the window to a workspace
keys-emergency = Emergency exit (always works)
set-key-app-grid = Show all apps
set-accent-custom = Any colour
set-bar-color = Bar colour
set-bar-color-h = Fills the bar when its background is solid or blurred
set-quiet = Hold Kabuk's notices back
set-quiet-h = Do not disturb: they come as one summary when it is turned off; that Kabuk had to start again still shows
set-bar-color-own = The theme's own
set-bar-color-custom = Any colour
set-bar-color-low = The theme's text is hard to read on this colour
set-key-drag = Move with the mouse (right button resizes)
set-key-press = Press the new shortcut…
set-reset-keys = Reset all shortcuts to their defaults
set-key-mods = Press the keys to hold…
set-version = Kabuk { $value }
set-mode-dark-h = The theme's dark colours, all day
set-mode-light-h = The theme's light colours, all day
set-mode-system-h = Dark or light, as Windows is set
set-mem = MB memory
set-not-running = Kabuk is not running
set-quit = Quit Kabuk
set-quit-h = The bar and the window manager stop; hidden windows, the taskbar and everything Kabuk changed come back
set-quit-btn = Quit
set-update-auto = Look for updates automatically
set-update-auto-h = Once a day, from GitHub. You are asked when there is a newer version.
set-update-install = Install updates automatically
set-update-install-h = The new version is installed while you are away, and Kabuk opens again. When off, you are asked first.
set-update-install-not = Works in a Kabuk installed with its setup. This copy only asks.
set-update-checking = Checking GitHub for a newer Kabuk…
set-update-latest = Kabuk is up to date
set-update-newer = Kabuk { $value } is out: download its setup and run it; it installs over this one and keeps your settings
set-update-get = Open the release
set-update-failed = GitHub could not be reached; try again later
set-store-missing = Not in the Microsoft Store version: it writes to Windows' own settings, which the Store keeps apps from. The version on GitHub has it.
set-update-store = Kabuk was installed from the Microsoft Store, which keeps it up to date
set-cursors = Mouse cursors
set-cursors-h = Kabuk's cursors follow the theme or your pick; yours come back when Kabuk exits
set-cursors-windows = Your own
set-cursors-kabuk = The theme's set
set-cursors-custom = My pick
set-cursor-style = Cursor style
set-cursor-color = Cursor colour
set-cursor-size = Cursor size
set-cursor-size-h = Windows' own pointer size while Kabuk's cursors are in use
cursor-style-round = Round
cursor-style-slim = Slim
cursor-style-circuit = Circuit
cursor-style-bold = Bold
cursor-style-block = Block
cursor-style-cartoon = Cartoon
cursor-style-comic = Comic
cursor-color-light = Light
cursor-color-dark = Dark
cursor-color-accent = Accent
cursor-size-normal = Normal
cursor-size-large = Large
cursor-size-huge = Very large
set-animations = Animations
set-animations-h = Off while Windows' animation effects are off, and in game mode
set-animations-full = Full
set-animations-reduced = Reduced
set-animations-off = Off
set-sys-theme = System theme
set-sys-colors = Colours
set-sys-colors-h = Windows' mode and accent colour follow the theme; yours come back when Kabuk exits
set-sys-colors-follow = Windows' accent colour follows the theme; its mode stays yours, as the theme follows it
set-drift = Your still picture drifts
set-drift-h = Your own wallpaper picture moves by two pixels every { $value } minutes, too little to see, so no pixel stays lit the same way
set-follow-look = Windows follow the theme
set-follow-look-h = Other apps' title bars take the theme's colours and corners
set-minimize = Minimise effect
set-minimize-h = How windows go into their icon on the bar and come back; with animations in full
set-minimize-genie = Genie
set-minimize-windows = Windows'
set-workspaces = Workspaces
set-workspaces-h = How many there are; each one spans every monitor
set-shown-workspaces = Workspaces on the bar
set-shown-workspaces-h = Always shown; the busy ones and the active one show too
set-ws-names = Workspace names
set-ws-names-h = On the bar's tooltips, the overview, the launcher and the previews; an empty one keeps its number
set-ws-name = Workspace { $value }
set-tiling-layout = Tiling layout
set-tiling-layout-h = Sets every workspace; the layout shortcut then switches one
set-layout-dwindle = Dwindle
set-layout-master = Master
set-double-click = Double-click to tile
set-double-click-h = Double-clicking a floating window's title tiles it again, in place of Windows' maximise
set-rule-defaults = Default rules
set-rule-defaults-h = The rules marked Default in the table; off, only yours apply
set-drift-every = Drift step
set-drift-every-h = Minutes between two steps of the picture
tabs-untitled = Untitled window
w-windows = Windows' wallpaper
w-windows-h = Your own · Kabuk leaves it alone
day-long-0 = Sunday
day-long-1 = Monday
day-long-2 = Tuesday
day-long-3 = Wednesday
day-long-4 = Thursday
day-long-5 = Friday
day-long-6 = Saturday
month-long-0 = January
month-long-1 = February
month-long-2 = March
month-long-3 = April
month-long-4 = May
month-long-5 = June
month-long-6 = July
month-long-7 = August
month-long-8 = September
month-long-9 = October
month-long-10 = November
month-long-11 = December
date-long = { $weekday }, { $day } { $month }
saver-settings-elsewhere = The screen saver's settings are in Kabuk Settings, on the Screen saver page.

## Create (the Wallpaper page's Create tab)

gen-name-claude = Claude
gen-name-openai = OpenAI
gen-name-ollama = Ollama
gen-why-reply = the answer held no wallpaper files
gen-why-format = its files did not follow the wallpaper format
gen-why-compile = the shader did not compile
gen-why-slow = a frame took { $value } ms at 4K (the limit is 4 ms)
gen-why-draw = it could not be drawn on this computer's GPU
gen-why-black = the background was not black
gen-why-bright = it was too bright on average ({ $value } %, the limit is 8 %)
gen-why-static = a bright area stayed in one place
gen-fail-no-key = Add an API key first
gen-fail-key = The API key was refused
gen-fail-no-model = No model is installed in Ollama
gen-fail-network = { $value } could not be reached
gen-fail-api = The model answered with an error ({ $value })
gen-fail-unreadable = { $value }'s answer could not be read
gen-fail-refused = Three tries did not pass. Last reason: { $value }
gen-fail-cancelled = Stopped
gen-key-ph = Paste the API key
gen-key-save = Save key
gen-try = Try { $value } of 3
gen-step-perf = Performance: { $value } ms per frame at 4K (limit 4 ms)
gen-step-oled = OLED: average brightness { $value } %, no bright area stays still
gen-note = The model writes the wallpaper; Kabuk checks it and sends one that fails back to be fixed, up to three times.
gen-stop = Stop
gen-ollama-missing = Ollama did not answer at { $value }
gen-ollama-model = Connected · local model { $value }
gen-ollama-url = Address
gen-ollama-url-h = Where Ollama answers, on this computer or on your network
gen-ollama-at = Local model at { $value }

## Installing (kabuk --install, --uninstall, --startup)

setup-title = Kabuk
setup-shortcut-settings = Kabuk Settings
setup-ask-startup = Should Kabuk start every time you sign in to Windows? You can change this later with "kabuk --startup on" or "off".
setup-installed = Kabuk is installed in { $path }. Start it from the Start menu.
setup-failed = Kabuk could not be installed: { $error }
setup-removed = Kabuk was removed and Windows is as it was. Your settings stay in { $path }.
setup-remove-failed = Kabuk could not be removed completely: { $error }
setup-startup-on = Kabuk will start when you sign in.
setup-startup-off = Kabuk will not start when you sign in.
setup-startup-blocked = Windows' settings keep Kabuk from starting when you sign in; turn it on in Settings › Apps › Startup.
store-description = A desktop shell for Windows: a bar on every monitor, tiling windows, a launcher and themes of its own. When it exits, Windows is as it was.
store-listing-description =
    Kabuk gives Windows a new desktop: its own bar on every monitor, windows that arrange themselves, a fast launcher and ten themes to choose from. The Windows taskbar steps aside while Kabuk runs; when Kabuk exits, Windows is exactly as it was.

    Your windows tile themselves side by side, or float where you put them, on nine workspaces that span all your monitors. Move, resize and switch them from the keyboard, or hold Alt and grab them anywhere. Minimised windows pour into their icon on the bar.

    The bar shows your workspaces, your apps, the system tray, notifications, media, volume, network, battery, the clock and the computer's load, with panels of its own for Wi-Fi, quick settings, the calendar and your notifications. The launcher finds apps, open windows, files and bookmarks as you type, and counts too; All apps lists everything you have installed.

    Each theme changes the bar, its panels and the wallpaper together, in dark or light. Animated wallpapers are drawn for OLED screens: true black, nothing bright that stays put. You can even describe a wallpaper and let an AI model of your choice draw it.

    Game mode steps aside when a game is in full screen. If anything ever goes wrong, Ctrl+Alt+Shift+End brings back every window and the Windows taskbar at once.

    Kabuk is free and open source (Apache 2.0). It collects nothing about you.
store-listing-feature-1 = A bar on every monitor: workspaces, apps, tray, network, battery, notifications, calendar, media, quick settings
store-listing-feature-2 = Windows that tile themselves, or float, on nine workspaces across your monitors
store-listing-feature-3 = A launcher for apps, windows, files and bookmarks, and All apps for everything installed
store-listing-feature-4 = Ten themes, dark and light: bar, panels and wallpaper together
store-listing-feature-5 = Animated wallpapers made for OLED screens
store-listing-feature-6 = The genie: windows pour into their icon as they minimise
store-listing-feature-7 = Game mode that steps aside for full-screen games
store-listing-feature-8 = Ctrl+Alt+Shift+End brings Windows back at any moment
store-listing-keywords = desktop shell, tiling window manager, taskbar, launcher, workspaces, themes, OLED
setup-store-managed = Kabuk was installed from the Microsoft Store: Windows installs, updates and removes it (Settings › Apps).
setup-confirm = Kabuk will be installed for you (no administrator rights needed). While it runs, its own bar takes the place of Windows' taskbar and it arranges your windows; when it exits, Windows is as it was. If anything ever goes wrong, Ctrl+Alt+Shift+End brings everything back. Install Kabuk now?
setup-done = Kabuk is installed and running. "Kabuk Settings" in the Start menu changes its look and behaviour; the "Kabuk" shortcut on your desktop starts it again. In a terminal, "kabuk --help" lists its commands. Ctrl+Alt+Shift+End brings Windows back at any time.
setup-no-payload = This setup holds no programs (it was built without them). Build it with tools\package.ps1.
setup-path-emptied = Your Windows Path holds only Kabuk's folder. An earlier Kabuk setup could not read a long Path and wrote it back with Kabuk's folder alone, so programs such as Claude Code (%USERPROFILE%\.local\bin) or npm (%APPDATA%\npm) are no longer found in a terminal. Add their folders again in Settings › System › About › Advanced system settings › Environment Variables. This setup no longer does that, and it keeps a copy of your Path before every change in %LOCALAPPDATA%\kabuk\path-backup.txt.

# What is wrong in kabuk.toml (the notices and Settings; PLAN M19 U1-U3).
cfg-at-line = Line { $line }: { $what }
cfg-syntax = the file is not valid TOML ({ $detail })
cfg-invalid = this value cannot be used ({ $detail })
cfg-schema = the file is for a newer Kabuk (schema { $found }; this one reads { $supported })
cfg-range = it must be between { $min } and { $max }
cfg-one-of = it must be one of { $list }
cfg-color = { $value } is not a colour (#rrggbb, or "theme")
cfg-shortcut-taken = { $chord } is already used by "{ $other }"
cfg-regex = not a valid regular expression ({ $detail })
cfg-url = { $value } is not an http(s) address
cfg-rule-match = a rule needs an exe, a class or a title
cfg-rule-action = a rule needs something to do
cfg-missing = a value is needed here
cfg-empty = the value is empty
cfg-duplicate = the value is listed twice
cfg-unknown-key = "{ $key }" is not a setting; it is ignored
cfg-no-schema = "schema" is missing; the current one is assumed
cfg-key-empty = the shortcut is empty
cfg-key-unknown = "{ $key }" is not a key
cfg-key-not-modifier = "{ $key }" cannot be held (Ctrl, Alt, Shift or Win)
cfg-key-twice = "{ $key }" is in the shortcut twice
cfg-key-order = "{ $key }" comes after the key; hold it first
cfg-key-two-keys = a shortcut has one key besides the ones held
cfg-key-no-key = the shortcut has no key besides the ones held
cfg-key-needs-modifier = the shortcut needs Ctrl, Alt or Win
cfg-key-reserved = Windows or Kabuk keeps this shortcut for itself
cfg-key-altgr = Ctrl+Alt on a letter is AltGr on Turkish keyboards
notify-config-rejected = kabuk.toml has a mistake
notify-config-defaults = The default settings are used. { $where }
notify-config-kept = The last working settings stay. { $where }
notify-config-unknown = kabuk.toml has a setting Kabuk does not know
notify-config-unknown-s = It is ignored. { $where }
notify-config-line = Line { $value }.
set-problems = kabuk.toml could not be read, so these are the default settings. Fix it, then the changes here are saved again:
set-open-config = Open kabuk.toml
set-search = Search settings
set-search-title = Search
set-search-count = { $value } found
set-search-none = No setting matches; try another word
set-file = Settings file
set-file-h = Everything set on these pages is kept in kabuk.toml
set-file-kind = Kabuk settings
set-file-export = Export settings
set-file-export-h = Saves kabuk.toml to a file of your choice, to keep or to take to another computer
set-file-export-btn = Export…
set-file-import = Import settings
set-file-import-h = Reads a saved file in place of the settings here; a file Kabuk cannot read is not taken
set-file-import-btn = Import…
set-file-exported = Saved: { $value }
set-file-imported = The settings were read from the file. The earlier ones are kept in { $value }
set-file-refused = { $value } was not taken; Kabuk cannot read it:
set-file-unreadable = The file could not be read: { $value }
set-file-not-saved = The file could not be saved: { $value }
set-file-undo = Bring back the earlier settings
set-file-runs = { $value } also holds settings that start programs. Import it only if it came from somewhere you trust:
set-file-runs-yes = Import anyway
set-file-run-dropdown = Drop-down terminal: { $value }
set-file-run-desktop = Desktop “{ $name }”: { $value }
set-file-run-profile = Layout “{ $name }”: { $value }
set-file-run-elevated = { $value } (as administrator)
set-file-undone = The earlier settings are back. The ones you left are kept in { $value }
set-reset-all = Reset all
set-reset-all-h = Every setting back to its default
set-reset-all-btn = Reset all…
set-reset-all-q = Set every setting back to its default?
set-reset-all-d = Shortcuts and window rules go back to their defaults too. Your layout profiles and text expansion snippets are kept, and so are the All apps arrangement, the wallpapers you created and your API keys, which are not settings. kabuk.toml is saved first as kabuk.toml.bak, so the settings can be brought back.
set-reset-all-yes = Reset all
set-reset-done = Every setting is back to its default. The earlier ones are kept in { $value }
set-key-windows-hint = Windows uses { $value } too; while Kabuk runs, this shortcut does Kabuk's action instead.

# Something asked for did not happen (PLAN M19 U6).
notify-failed-open = It did not open
notify-failed-command = Windows did not do that
notify-failed-settings = The settings did not open
notify-failed-switch = It did not change
notify-failed-brightness = The brightness did not change
notify-failed-output = The sound output did not change
notify-failed-dropdown = The drop-down terminal did not start
notify-failed-copy = It was not copied
notify-failed-s = Kabuk's log says why.

# The tiling layout changed (PLAN M19 U7).
notify-layout-dwindle = Dwindle layout
notify-layout-dwindle-s = Each new window splits the last one.
notify-layout-master = Master layout
notify-layout-master-s = One large window, the others in a column beside it.

# The shell came back after a stop; an elevated program floats (PLAN M19 U12, U13).
notify-restarted = Kabuk started again
notify-restarted-s = It stopped unexpectedly; its log says why.
notify-elevated = A program runs as administrator
notify-elevated-s = Kabuk cannot move its windows, so they float. Start Kabuk as administrator to arrange them too.
notify-quiet-off = Do not disturb is off
notify-quiet-missed = { $value } notices held back while not to be disturbed
notify-already-running = Kabuk is already running
notify-already-running-s = It was started again; this one stays.
notify-updated = Kabuk is up to date
notify-updated-s = Version { $value } was installed while you were away.
notify-started-again = Kabuk was already running
notify-started-again-s = It was started again and took over from the one running.
notify-float-every-s = Every workspace floats now
notify-tile-every-s = Every workspace tiles again

# A bar module's tooltip (PLAN M19 U15).
tip-workspace = Workspace { $value }
workspace-named = Workspace { $value } · { $name }

# What a screen reader says of a bar module: its name, then its value (DECISIONS D97).
acc-part = { $label }: { $value }
# The media card's buttons, drawn as pictures only.
acc-media-previous = Previous track
acc-media-toggle = Play or pause
acc-media-next = Next track
# A level a screen reader can set (PLAN M19 U17): a brightness, the volume's mute buttons.
acc-brightness = Brightness
acc-brightness-main = Brightness, Monitor { $value } (main)
acc-brightness-of = Brightness, Monitor { $value }
acc-mute = Mute
acc-unmute = Unmute
acc-mute-app = Mute { $value }
acc-unmute-app = Unmute { $value }
# The badge that hides an app while the app grid is edited.
acc-grid-hide = Hide { $value }
# An overview cell without windows.
acc-empty = empty
# What a screen reader calls Kabuk's notices.
acc-notice = Kabuk notice

# The launcher while its entries are still gathered (PLAN M19 U20).
l-searching = Searching…

# The screen saver's switch (asked for by the user on 2026-10-31).
set-saver-on = Screen saver
set-saver-on-h = Starts after the wait chosen below
set-saver-off-h = Off: no screen saver starts by itself. The shortcut and the hot corner still start the one chosen

# Damla's island.
island-name = Island
island-desktop = Desktop
island-no-value = –
island-nothing-plays = Nothing is playing
island-cpu = CPU
island-ram = RAM
island-gpu = GPU
island-net = MB/s
island-prev = Previous page
island-next = Next page
island-launcher = Launcher
island-grid = All apps
island-overview = Overview
island-volume = Volume
island-quick = Quick settings
island-power = Power
island-track-prev = Previous track
island-track-play = Play or pause
island-track-next = Next track
cal-week-head = Wk
cal-week = Week { $value }
cal-tomorrow = Tomorrow
cal-yesterday = Yesterday
cal-in-days = In { $value } days
cal-days-ago = { $value } days ago

## Screen capture (kabuk-capture)

cap-title = Screen capture
cap-picture = Screenshot
cap-video = Screen recording
cap-rectangle = Rectangle
cap-window = Window
cap-screen = Full screen
cap-all = All monitors
cap-free = Freeform
cap-marking = Mark up before capturing
cap-delay = Delay
cap-seconds = { $n } s
cap-text = Extract text
cap-color = Pick a colour
cap-scroll = Scrolling capture
cap-more = More
cap-close = Close
cap-cancel = Cancel
cap-hint-color = Click to copy the colour. Turn the wheel for HEX, RGB or HSL.
cap-hint-rectangle = Drag to choose an area
cap-hint-window = Click a window
cap-hint-screen = Click a monitor
cap-hint-free = Draw around an area
cap-start = Start
cap-copy-text = Copy text
cap-take = Capture
cap-microphone = Microphone
cap-sound = System sound
cap-pointer = Mouse pointer
cap-join-lines = Remove line breaks
cap-copy-table = Copy as table
cap-tighten = Fit to content
cap-copy = Copy
cap-save-as = Save as
cap-share = Share
cap-edit = Edit
cap-folder = Show in folder
cap-drawer = Send to the drawer
update-out = Kabuk { $value } is out
update-ask = Open the download page?
update-get = Open the page
update-later = Later
update-skip = Skip this version
cap-done-both = Copied and saved
cap-done-copied = Copied
cap-done-saved = Saved
cap-done-neither = Captured. Edit it to copy or save it.
cap-done-text = Text copied
cap-done-color = Colour copied
cap-no-language = Windows has no language it can read text in. Add one in Windows' language settings.
cap-no-capture = The screen could not be captured.
cap-not-copied = Could not be copied.
cap-not-saved = Could not be saved.
cap-not-shared = Could not be shared.
cap-not-in-drawer = Could not be put in the drawer.
cap-not-opened = Could not be opened.
cap-not-readable = This file could not be opened.
cap-file-picture = Screenshot
cap-file-video = Screen recording
cap-files-pictures = Pictures
cap-files-videos = Videos
cap-files-gif = Animated pictures
cap-tool-pick = Select
cap-tool-pen = Pen
cap-tool-highlighter = Highlighter
cap-tool-eraser = Eraser
cap-tool-shapes = Shapes
cap-tool-emoji = Emoji
cap-tool-text = Text
cap-tool-blur = Blur
cap-tool-redact = Black out
cap-shape-square = Rectangle
cap-shape-oval = Oval
cap-shape-line = Line
cap-shape-arrow = Arrow
cap-undo = Undo
cap-redo = Redo
cap-less = { $what }: less
cap-more-of = { $what }: more
cap-color-none = No fill
cap-width = Thickness
cap-opacity = Opacity
cap-size = Size
cap-strength = Strength
cap-erase-all = Erase all
cap-outline = Outline
cap-fill = Fill
cap-font = Font
cap-bold = Bold
cap-italic = Italic
cap-underline = Underline
cap-left = Align left
cap-center = Centre
cap-right = Align right
cap-top = Align to the top
cap-middle = Align to the middle
cap-bottom = Align to the bottom
cap-letters = Text colour
cap-highlight = Background
cap-ruler = Ruler
cap-delete = Delete
cap-new = New screenshot
cap-new-video = New recording
cap-open = Open a file
cap-menu = More options
cap-crop = Crop
cap-crop-done = Crop
cap-turn-left = Rotate left
cap-turn-right = Rotate right
cap-scan = Text and codes
cap-zoom-in = Zoom in
cap-zoom-out = Zoom out
cap-whole = Actual size
cap-fit = Fit to window
cap-print = Print
cap-paint = Edit in Paint
cap-bing = Search with Bing
cap-copilot = Ask Copilot
cap-click-to-do = Click to Do
cap-settings = Settings
cap-ask = Save the changes?
cap-ask-save = Save
cap-ask-drop = Don't save
cap-empty = Take a screenshot, or drop a picture here
cap-reading = Reading the text…
cap-no-text = No text or codes found
cap-copy-all = Copy all text
cap-copy-picked = Copy selected
cap-redact = Black out selected
cap-redact-private = Hide e-mails and phone numbers
cap-show-private = Show them again
cap-code-open = Open link
cap-code-mail = Write e-mail
cap-code-call = Call
cap-code-copy = Copy
cap-play = Play
cap-pause = Pause
cap-resume = Resume
cap-stop = Stop
cap-discard = Discard
cap-microphones = Choose the microphone
cap-mute = Mute
cap-unmute = Unmute
cap-quieter = Quieter
cap-louder = Louder
cap-trim = Trim
cap-trim-done = Apply
cap-trim-undo = Undo the trim
cap-working = Working…
cap-gif = GIF
cap-gif-low = Low quality
cap-gif-high = High quality
cap-gif-long = Only the first 30 seconds become a GIF.
cap-clipchamp = Edit in Clipchamp
cap-ask-video = Save the recording?
cap-scrolling = Scrolling… { $n } px. Press Esc or move the mouse out of the area to stop.
cap-files-all = Pictures and videos
cap-protected = This window does not allow captures, so it may be black.
cap-no-folder = The recordings' folder could not be opened.
cap-no-microphone = The microphone is gone. The recording goes on without it.
cap-no-sound = The system sound is gone. The recording goes on without it.
cap-end-disk = The disk is full.
cap-end-gone = What was recorded is gone, so the recording ended.
cap-end-long = The recording reached its longest length.
cap-end-failed = The recording failed.
cap-not-trimmed = The recording could not be trimmed.
cap-not-made = The GIF could not be made.

# Settings › Screen capture (PLAN M24)
nav-capture = Screen capture
set-cap-desc = Screenshots, screen recordings and text from the screen.
set-cap-keys = Shortcuts
set-cap-take-over = Use Kabuk for Windows' capture shortcuts
set-cap-take-over-h = Win+Shift+S, Win+Shift+R, Win+Shift+T and PrtSc. When off, they open Snipping Tool.
set-cap-pictures = Screenshots
set-cap-open-editor = Open the editor after a screenshot
set-cap-open-editor-h = When off, a small preview comes up in the corner.
set-cap-save-pictures = Save screenshots automatically
set-cap-save-pictures-h = To the folder below, as soon as they are taken.
set-cap-pictures-folder = Screenshot folder
set-cap-pictures-own = Pictures, Screenshots
set-cap-folder-pick = Choose…
set-cap-copy-pictures = Copy screenshots to the clipboard
set-cap-copy-pictures-h = Ready to paste as soon as they are taken.
set-cap-copy-changes = Copy again after each change
set-cap-copy-changes-h = A screenshot you mark up replaces the one on the clipboard.
set-cap-ask-pictures = Ask before closing an unsaved screenshot
set-cap-ask-pictures-h = Only when it has changes that would be lost.
set-cap-several = Open each capture in its own window
set-cap-several-h = When off, a new capture replaces the one that is open.
set-cap-hdr = Correct HDR colours
set-cap-hdr-h = Captures from an HDR monitor look right on other screens.
set-cap-border = Add an outline to screenshots
set-cap-border-h = A line around the edge of each new one.
set-cap-border-color = Outline colour
set-cap-border-width = Outline thickness
set-cap-border-preview = Preview
set-cap-videos = Screen recordings
set-cap-save-videos = Save recordings automatically
set-cap-save-videos-h = As an MP4 file, when the recording ends.
set-cap-videos-folder = Recording folder
set-cap-videos-own = Videos, Screen Recordings
set-cap-copy-videos = Copy recordings to the clipboard
set-cap-copy-videos-h = You can paste the file straight into a message or a folder.
set-cap-ask-videos = Ask before closing an unsaved recording
set-cap-ask-videos-h = Only when it would be lost.
set-cap-microphone = Record the microphone
set-cap-microphone-h = How a new recording starts. You can change it while recording.
set-cap-sound = Record system sound
set-cap-sound-h = What the computer plays. You can change it while recording.
set-cap-pointer = Show the mouse pointer
set-cap-pointer-h = In recordings.
set-cap-text = Text
set-cap-scan = Look for text when a screenshot opens
set-cap-scan-h = The text can be selected at once. It is read on this computer.
set-cap-copy-text = Copy extracted text at once
set-cap-copy-text-h = The text extractor copies as soon as you choose an area.
set-cap-join = Remove line breaks
set-cap-join-h = Extracted text is copied as one paragraph.
set-cap-emails = Hide e-mail addresses
set-cap-emails-h = With “Hide e-mails and phone numbers” in the editor.
set-cap-phones = Hide phone numbers
set-cap-phones-h = With “Hide e-mails and phone numbers” in the editor.
set-cap-pinned = Tools on the capture bar
set-cap-pinned-h = The others are under More.

# Settings › Text expansion (PLAN M25)
nav-expansion = Text expansion
set-exp-desc = Type a short abbreviation in any program and it becomes the longer text. Never in password fields, programs run as administrator or full-screen programs.
set-exp-on = Expand abbreviations as you type
set-exp-on-h = Kabuk looks at the last few characters you typed. They stay in memory and are never saved or sent.
set-exp-list = Snippets
set-exp-none = No snippets yet.
set-exp-new = Add snippet
set-exp-trigger = Abbreviation
set-exp-trigger-h = Begin with a character you rarely type before a letter, so it does not expand by accident.
set-exp-trigger-ph = :mail
set-exp-text = Text
set-exp-text-h = It may have several lines.
set-exp-insert = Put into the text
set-exp-date = Date
set-exp-time = Time
set-exp-clipboard = Clipboard text
set-exp-caret = Cursor position
set-exp-word = Only at the start of a word
set-exp-word-h = It does not expand in the middle of a word.
set-exp-case = Follow capitals
set-exp-case-h = Typed with a capital first letter the text begins with one; typed in capitals it is all capitals.
set-exp-need-trigger = Enter an abbreviation.
set-exp-need-text = Enter the text.
set-exp-taken = Another snippet has this abbreviation.
set-exp-espanso = Use espanso's snippets too
set-exp-espanso-h = Read from espanso's match folder when Kabuk starts and when these settings change. Your own snippets come first. Close espanso, or both will expand.
set-exp-paste = Paste text longer than
set-exp-paste-h = Longer text, and text of several lines, is pasted at once. What you had copied is then put back.
set-exp-chars = characters

# The introduction (PLAN M26)
wel-hello = Welcome to Kabuk
wel-hello-d = Your desktop has a new shell. Let's set it up together in a minute: how it looks, how your windows stand, and the few keys worth knowing.
wel-look = Pick a look
wel-look-d = Your desktop changes as you choose. You can change it again at any time.
wel-windows = How should windows open?
wel-windows-d = Kabuk can place your windows for you, or leave them where you put them.
wel-tiled = Side by side
wel-tiled-h = Each new window takes its own place; nothing is left underneath.
wel-free = Freely
wel-free-h = Windows open over one another, as you are used to in Windows.
wel-bar = Where should the bar be?
wel-bar-d = The bar holds your apps, workspaces, the clock and quick settings.
wel-keys = Try the shortcuts
wel-keys-d = Press them now: nothing happens on your desktop, you see what they do on the right. You can also click one.
wel-key-launcher = Find apps, files and settings
wel-key-workspace = Go to the second workspace
wel-key-overview = See every workspace at once
wel-key-float = Lift a window out of the row
wel-done = All set
wel-done-d = Your desktop is ready. Everything you chose here is in Settings too.
wel-help-keys = Shows all the shortcuts whenever you forget one.
wel-help-exit = The emergency exit: closes Kabuk and brings Windows' own desktop back.
wel-start = Start
wel-next = Next
wel-back = Back
wel-skip = Skip
wel-finish = Finish
wel-settings = More settings
wel-step = Step { $value }
set-welcome = Introduction
set-welcome-h = The steps shown on the first start: look, windows, bar and shortcuts
set-welcome-btn = Show again
