// "Your day" in hero / tall / wide.
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import St from 'gi://St';

import {drawDayChart, drawMoments} from './draw.js';
import {BentoTile, label, textButton} from './widgets.js';

const SPLIT = [
    ['work', [0.42, 0.72, 1]],
    ['watch', [0.62, 0.55, 0.95]],
    ['social', [1, 0.62, 0.2]],
    ['read', [0.4, 0.82, 0.6]],
];

export class DayTile extends BentoTile {
    constructor(opts) {
        super('day', opts);
        this.theme = opts.theme;
        this._arc = [];
        this._minutes = {};
        this._moments = [];
        this._tl = null;
    }

    build(slot) {
        this._chart = this._split = this._story = this._head = this._strip = this._list = this._remember = this._hint = null;
        this._head = label('Your day', 'hv-tile-label');
        this.actor.add_child(this._head);
        this._story = new St.Label({style_class: slot === 'hero' ? 'hv-story-lg' : 'hv-story', text: ''});
        this._story.clutter_text.line_wrap = true;
        this._story.clutter_text.ellipsize = 3;
        this._story.clutter_text.line_wrap_mode = 2;
        this.actor.add_child(this._story);

        if (slot !== 'wide') {
            this._chart = new St.DrawingArea({style_class: 'hv-chart', x_expand: true, y_expand: true});
            this._chart.connect('repaint', a => {
                const [w, h] = a.get_surface_size();
                const cr = a.get_context();
                const now = GLib.DateTime.new_now_local();
                drawDayChart(cr, w, h, this._arc, this.theme.palette, now.get_hour() + now.get_minute() / 60);
                cr.$dispose();
            });
            this.actor.add_child(this._chart);

            // The memory timeline replaces the mood chart once you opt in.
            this._strip = new St.DrawingArea({style_class: 'hv-chart', height: 34, x_expand: true});
            this._strip.connect('repaint', a => {
                const [w, h] = a.get_surface_size();
                const cr = a.get_context();
                const now = GLib.DateTime.new_now_local();
                drawMoments(cr, w, h, this._moments, this.theme.palette, now.get_hour() + now.get_minute() / 60);
                cr.$dispose();
            });
            this.actor.add_child(this._strip);
            this._list = new St.BoxLayout({orientation: Clutter.Orientation.VERTICAL, style_class: 'hv-moments'});
            this.actor.add_child(this._list);
            this._hint = label('', 'hv-small');
            this._hint.clutter_text.line_wrap = true;
            this.actor.add_child(this._hint);
            this._remember = textButton('Remember my day', 'hv-chip-accent', () => this.send({t: 'toggle', source: 'memory', on: true}));
            const row = new St.BoxLayout();
            row.add_child(this._remember);
            this.actor.add_child(row);
        }
        this._split = new St.DrawingArea({style_class: 'hv-split', height: 6, x_expand: true});
        this._split.connect('repaint', a => {
            const [w, h] = a.get_surface_size();
            const cr = a.get_context();
            const total = SPLIT.reduce((s, [k]) => s + (this._minutes[k] || 0), 0);
            if (total <= 0) {
                cr.setSourceRGBA(...this.theme.palette.tickDim);
                cr.rectangle(0, 0, w, h);
                cr.fill();
            } else {
                let x = 0;
                for (const [k, c] of SPLIT) {
                    const seg = ((this._minutes[k] || 0) / total) * w;
                    cr.setSourceRGBA(c[0], c[1], c[2], 1);
                    cr.rectangle(x, 0, Math.max(0, seg - 1.5), h);
                    cr.fill();
                    x += seg;
                }
            }
            cr.$dispose();
        });
        this.actor.add_child(this._split);
    }

    updateToday(t) {
        this._arc = t.arc || [];
        this._minutes = t.minutes || {};
        const b = t.focus_blocks || 0;
        if (this._head)
            this._head.text = b ? `Your day · ${b} focus block${b === 1 ? '' : 's'}` : 'Your day';
        this._today = t;
        if (this._story && !(this._tl?.enabled && this._moments.length))
            this._story.text = t.story || '';
        this.redraw();
    }

    updateTimeline(tl) {
        this._tl = tl;
        const hourOf = ts => {
            const d = GLib.DateTime.new_from_unix_local(ts);
            return d.get_hour() + d.get_minute() / 60;
        };
        this._moments = (tl.moments || []).map(m => ({...m, hour: hourOf(m.ts)}));
        this._refreshTimelineView();
    }

    _refreshTimelineView() {
        if (!this._strip)
            return;
        const tl = this._tl;
        const on = !!tl?.enabled && this._moments.length > 0;
        // With memory off there is no timeline to show: explain it and offer to turn it on.
        this._chart.visible = !on && !(tl && !tl.enabled);
        this._strip.visible = on;
        this._list.visible = on;
        this._hint.visible = !!tl && !tl.enabled;
        this._remember.get_parent().visible = !!tl && !tl.enabled;
        if (tl && !tl.enabled)
            this._hint.text = 'Your day isn’t being remembered. Turn it on to keep a local timeline of songs, commits and milestones.';
        this._list.destroy_all_children();
        if (on) {
            const glyph = {song: '●', commit: '◆', note: '■', milestone: '✦', project: '◆'};
            const keep = this._moments.slice(-(this.slot === 'hero' ? 3 : 2)).reverse();
            for (const m of keep) {
                const row = new St.BoxLayout({style_class: 'hv-moment'});
                const time = GLib.DateTime.new_from_unix_local(m.ts).format('%H:%M');
                row.add_child(label(time, 'hv-small'));
                row.add_child(label(`${glyph[m.kind] ?? '•'}`, 'hv-moment-glyph'));
                const txt = label(m.title, 'hv-moment-text', {x_expand: true});
                txt.clutter_text.ellipsize = 3;
                row.add_child(txt);
                this._list.add_child(row);
            }
        }
        this._story.text = on && this._tl.summary ? this._tl.summary : (this._today?.story || '');
        this.redraw();
    }

    redraw() {
        this._chart?.queue_repaint();
        this._strip?.queue_repaint();
        this._split?.queue_repaint();
    }
}
