// "On my mind": the latest thoughts you captured, and a button to add one.
import Clutter from 'gi://Clutter';
import St from 'gi://St';

import {BentoTile, agoTs, label, onTap, textButton} from './widgets.js';

const meta = n => {
    const tags = (n.tags || []).filter(t => t !== 'question').map(t => `#${t}`).join(' ');
    return [agoTs(n.ts), tags, n.track ? `♪ ${n.track}` : ''].filter(Boolean).join(' · ');
};

const lines = (l, n = 2) => {
    l.clutter_text.line_wrap = true;
    l.clutter_text.ellipsize = 3;
    l.clutter_text.set_line_alignment?.(0);
    return l;
};

export class NotesTile extends BentoTile {
    constructor(opts) {
        super('notes', opts);
        this._onCapture = opts.onCapture ?? (() => {});
    }

    build(slot) {
        this._rows = [];
        const capture = () => textButton('Capture', 'hv-chip-accent', () => this._onCapture());
        if (slot === 'wide') {
            this.actor.orientation = Clutter.Orientation.HORIZONTAL;
            this.actor.add_style_class_name('hv-gap12');
            const left = new St.BoxLayout({orientation: Clutter.Orientation.VERTICAL, x_expand: true, y_align: Clutter.ActorAlign.CENTER});
            left.add_child(label('On my mind', 'hv-tile-label'));
            const t = label('', 'hv-note-text');
            t.clutter_text.ellipsize = 3;
            const m = label('', 'hv-small');
            m.clutter_text.ellipsize = 3;
            left.add_child(t);
            left.add_child(m);
            this._rows.push({t, m});
            this.actor.add_child(left);
            const right = new St.BoxLayout({y_align: Clutter.ActorAlign.CENTER});
            right.add_child(capture());
            this.actor.add_child(right);
            return;
        }
        if (slot === 'square') {
            this.actor.reactive = true;
            onTap(this.actor, () => this._onCapture());
            this.actor.add_child(label('Notes', 'hv-tile-label'));
            const t = lines(label('', 'hv-note-text'));
            this.actor.add_child(t);
            this._rows.push({t, m: null});
            return;
        }
        this.actor.add_child(label('On my mind', 'hv-tile-label'));
        const count = slot === 'hero' ? 2 : 2;
        for (let i = 0; i < count; i++) {
            const box = new St.BoxLayout({orientation: Clutter.Orientation.VERTICAL, style_class: 'hv-note'});
            const t = lines(label('', 'hv-note-text'));
            const m = label('', 'hv-small');
            m.clutter_text.ellipsize = 3;
            box.add_child(t);
            box.add_child(m);
            this.actor.add_child(box);
            this._rows.push({t, m, box});
        }
        const row = new St.BoxLayout({y_expand: true, y_align: Clutter.ActorAlign.END});
        row.add_child(capture());
        this.actor.add_child(row);
    }

    update(f) {
        const notes = f.notes ?? [];
        this._rows.forEach((r, i) => {
            const n = notes[i];
            if (r.box)
                r.box.visible = !!n || i === 0;
            if (!n) {
                r.t.text = i === 0 ? 'Nothing yet. Capture a thought.' : '';
                if (r.m) r.m.text = '';
                return;
            }
            r.t.text = n.text;
            if (r.m) r.m.text = meta(n);
        });
    }
}
