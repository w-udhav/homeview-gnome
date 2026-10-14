// Quick capture: a small box that appears over everything, takes one line,
// and saves it. Enter saves, Esc or a click outside cancels. Nothing else on
// screen needs to change, so you never leave what you were doing.
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

export class Capture {
    constructor({send, theme}) {
        this._send = send;
        this._theme = theme;
        this._grab = null;
        this._closeId = 0;

        // Full-screen click catcher, so a click outside the box cancels.
        this.actor = new St.Widget({
            layout_manager: new Clutter.BinLayout(),
            reactive: true,
            visible: false,
            x_expand: true,
            y_expand: true,
        });
        this.actor.connect('button-press-event', () => {
            this.close();
            return Clutter.EVENT_STOP;
        });

        this._card = new St.BoxLayout({
            orientation: Clutter.Orientation.VERTICAL,
            style_class: 'hv-capture',
            reactive: true,
            x_align: Clutter.ActorAlign.CENTER,
            y_align: Clutter.ActorAlign.START,
        });
        this._card.connect('button-press-event', () => Clutter.EVENT_STOP);
        this._title = new St.Label({style_class: 'hv-capture-title', text: 'Capture a thought'});
        this._entry = new St.Entry({
            style_class: 'hv-capture-entry',
            hint_text: 'What’s on your mind?   #idea  #next',
            can_focus: true,
            accessible_name: 'Capture a thought',
        });
        this._hint = new St.Label({style_class: 'hv-capture-hint', text: 'Enter to save · Esc to cancel'});
        this._card.add_child(this._title);
        this._card.add_child(this._entry);
        this._card.add_child(this._hint);
        this.actor.add_child(this._card);

        this._entry.clutter_text.connect('activate', () => this._save());
        this._entry.clutter_text.connect('key-press-event', (_a, ev) => {
            if (ev.get_key_symbol() === Clutter.KEY_Escape) {
                this.close();
                return Clutter.EVENT_STOP;
            }
            return Clutter.EVENT_PROPAGATE;
        });

        Main.layoutManager.uiGroup.add_child(this.actor);
    }

    get isOpen() {
        return this.actor.visible;
    }

    open() {
        if (this.isOpen)
            return;
        if (this._closeId) {
            GLib.source_remove(this._closeId);
            this._closeId = 0;
        }
        const mon = Main.layoutManager.primaryMonitor;
        this.actor.set_position(mon.x, mon.y);
        this.actor.set_size(mon.width, mon.height);
        this._card.style = `margin-top: ${Math.round(mon.height * 0.22)}px;`;
        this._card.remove_style_class_name('hv-dark');
        this._card.remove_style_class_name('hv-light');
        this._card.add_style_class_name(this._theme.cssClass);
        this._entry.set_text('');
        this._hint.text = 'Enter to save · Esc to cancel';
        this.actor.show();
        this._grab = Main.pushModal(this.actor, {actionMode: Shell.ActionMode.POPUP});
        if (!this._grab) {
            this.actor.hide();
            return;
        }
        this._entry.grab_key_focus();
    }

    _save() {
        const text = this._entry.get_text().trim();
        if (!text) {
            this.close();
            return;
        }
        this._send({t: 'note', text});
        this._hint.text = 'Saved';
        this._entry.reactive = false;
        this._closeId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 650, () => {
            this._closeId = 0;
            this._entry.reactive = true;
            this.close();
            return GLib.SOURCE_REMOVE;
        });
    }

    close() {
        if (this._grab) {
            Main.popModal(this._grab);
            this._grab = null;
        }
        this.actor.hide();
    }

    destroy() {
        if (this._closeId) {
            GLib.source_remove(this._closeId);
            this._closeId = 0;
        }
        this.close();
        this.actor.destroy();
    }
}
