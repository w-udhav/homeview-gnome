// The companion strip: the face (a small one, like the panel icon), a line
// saying what it sees, and the four modes. Picking a mode is the only thing
// here that re-ranks the popup immediately, because you asked for it.
import Atk from 'gi://Atk';
import Clutter from 'gi://Clutter';
import St from 'gi://St';

import {drawFace} from '../face.js';
import {POSE_LABEL} from '../robot.js';
import {cap, label, onTap, textButton} from './widgets.js';

export const MODES = [
    {id: 'listen', name: 'Listen', icon: 'audio-headphones-symbolic'},
    {id: 'build', name: 'Build', icon: 'utilities-terminal-symbolic'},
    {id: 'think', name: 'Think', icon: 'accessories-text-editor-symbolic'},
    {id: 'play', name: 'Play', icon: 'input-gaming-symbolic'},
];

export class Companion {
    constructor({send, theme, onMode}) {
        this._theme = theme;
        this._send = send;
        this._onMode = onMode;
        this._frame = null;
        this._mode = null;
        this._suggestion = null;

        this.actor = new St.BoxLayout({orientation: Clutter.Orientation.VERTICAL, style_class: 'hv-companion'});
        const row = new St.BoxLayout({style_class: 'hv-companion-row'});

        this._face = new St.DrawingArea({width: 56, height: 34, y_align: Clutter.ActorAlign.CENTER, accessible_name: 'Homeview'});
        this._face.connect('repaint', a => {
            const [w, h] = a.get_surface_size();
            const cr = a.get_context();
            if (this._frame)
                drawFace(cr, w, h, this._frame, {still: this._theme.reduceMotion});
            cr.$dispose();
        });
        row.add_child(this._face);

        this._caption = label('', 'hv-companion-caption', {x_expand: true});
        this._caption.clutter_text.ellipsize = 3;
        row.add_child(this._caption);

        this._btns = new Map();
        const chips = new St.BoxLayout({style_class: 'hv-mode-row', y_align: Clutter.ActorAlign.CENTER});
        for (const m of MODES) {
            const b = new St.Button({
                style_class: 'hv-mode',
                can_focus: true,
                reactive: true,
                accessible_name: `${m.name} mode`,
                child: new St.Icon({icon_name: m.icon, style_class: 'hv-mode-icon'}),
            });
            onTap(b, () => this._onMode(this._mode === m.id ? 'auto' : m.id));
            chips.add_child(b);
            this._btns.set(m.id, b);
        }
        row.add_child(chips);
        this.actor.add_child(row);

        this._hint = new St.BoxLayout({style_class: 'hv-companion-hint'});
        this._hintBtn = textButton('', '', () => this._suggestion && this._onMode(this._suggestion));
        this._hint.add_child(this._hintBtn);
        this._hint.hide();
        this.actor.add_child(this._hint);
    }

    setFrame(f) {
        this._frame = f;
        const mode = f.mode ?? null;
        if (mode !== this._mode) {
            this._mode = mode;
            for (const [id, b] of this._btns) {
                if (id === mode) b.add_style_pseudo_class('checked');
                else b.remove_style_pseudo_class('checked');
                try {
                    b.accessible_role = Atk.Role.TOGGLE_BUTTON;
                    if (id === mode) b.add_accessible_state(Atk.StateType.CHECKED);
                    else b.remove_accessible_state(Atk.StateType.CHECKED);
                } catch (e) {
                    // accessibility bridge not available
                }
            }
        }
        // A spoken line (it fades after a few seconds) beats the status caption.
        const caption = f.offline ? 'Homeview isn’t running' : f.voice ? f.voice : mode ? `${cap(mode)} mode` : (POSE_LABEL[f.pose] ?? '');
        if (this._caption.text !== caption)
            this._caption.text = caption;

        const sug = f.mode_suggestion ?? null;
        if (sug !== this._suggestion) {
            this._suggestion = sug;
            this._hint.visible = !!sug;
            if (sug)
                this._hintBtn.label = `Switch to ${cap(sug)}?`;
        }
        this._face.queue_repaint();
    }
}
