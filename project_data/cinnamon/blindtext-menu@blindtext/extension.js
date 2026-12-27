// The menu marks as focused the button that the arrows reach, but it does not take the mark away
// from the program before. Going back to a program that keeps its mark tells nothing to a screen
// reader. Here every button loses the mark before the next one takes it.

const Atk = imports.gi.Atk;
const GLib = imports.gi.GLib;
const AppletManager = imports.ui.appletManager;

const MENU = "menu@cinnamon.org";
const BOXES = ["categoriesBox", "applicationsBox", "favoriteAppsBox", "favoritesBox", "placesBox",
    "systemBox", "systemButtonsBox"];
// The menu may load late, so the first tries are quick and the others go on slowly.
const QUICK_SECONDS = 2;
const QUICK_TRIES = 60;
const SLOW_SECONDS = 30;

let patched = [];
let retry = 0;
let watch = 0;

// Take the mark away from every button of the menu.
function forgetFocus(menu) {
    for (const name of BOXES) {
        const box = menu[name];
        if (box && box.get_children)
            box.get_children().forEach(child => {
                if (child.remove_accessible_state)
                    child.remove_accessible_state(Atk.StateType.FOCUSED);
            });
    }
}

// The buttons of an older menu have no name for a screen reader.
function nameButton(button) {
    if (!button.actor.get_accessible_name() && button.label)
        button.actor.set_accessible_name(button.label.get_text());
}

// Follow each button that the arrows or the pointer reach, and tell whether the menu lets it.
function patch(menu) {
    const type = Object.getPrototypeOf(menu);
    if (patched.some(entry => entry.type === type))
        return true;
    const original = type._buttonEnterEvent;
    if (!original)
        return false;
    type._buttonEnterEvent = function (button) {
        forgetFocus(this);
        original.call(this, button);
        nameButton(button);
        button.actor.add_accessible_state(Atk.StateType.FOCUSED);
    };
    patched.push({ type, original });
    return true;
}

// Wait for the menu, which the panel may load after this extension.
function findMenu() {
    if (retry)
        GLib.source_remove(retry);
    tryLater(QUICK_TRIES);
}

function tryLater(quickTries) {
    const seconds = quickTries > 0 ? QUICK_SECONDS : SLOW_SECONDS;
    retry = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, seconds, () => {
        const ready = AppletManager.getRunningInstancesForUuid(MENU).map(patch);
        retry = 0;
        if (ready.length === 0 || ready.includes(false))
            tryLater(quickTries - 1);
        return GLib.SOURCE_REMOVE;
    });
}

function init() {
}

function enable() {
    findMenu();
    watch = global.settings.connect("changed::enabled-applets", findMenu);
}

function disable() {
    if (retry)
        GLib.source_remove(retry);
    global.settings.disconnect(watch);
    patched.forEach(({ type, original }) => {
        type._buttonEnterEvent = original;
    });
    retry = 0;
    patched = [];
}
