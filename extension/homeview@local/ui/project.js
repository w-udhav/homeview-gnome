// The project tile: what you are building right now, from your newest Claude
// Code session and git. Name, branch, last commit, the next task, and how long
// you have been in flow.
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import St from 'gi://St';

import {BentoTile, label, textButton} from './widgets.js';

function ago(ts) {
    if (!ts)
        return '';
    const s = Math.max(0, GLib.DateTime.new_now_local().to_unix() - ts);
    if (s < 90) return 'just now';
    if (s < 3600) return `${Math.floor(s / 60)}m ago`;
    if (s < 86400) return `${Math.floor(s / 3600)}h ago`;
    return `${Math.floor(s / 86400)}d ago`;
}

const flow = secs => {
    const m = Math.floor(secs / 60);
    if (m < 1) return '';
    return m >= 60 ? `${Math.floor(m / 60)}h ${String(m % 60).padStart(2, '0')}m` : `${m}m`;
};

const ellipsize = l => {
    l.clutter_text.ellipsize = 3;
    return l;
};

export class ProjectTile extends BentoTile {
    build(slot) {
        this._name = this._meta = this._commit = this._next = this._flow = this._open = null;
        const hero = slot === 'hero';
        if (slot === 'wide') {
            this.actor.vertical = false;
            this.actor.add_style_class_name('hv-gap12');
            const left = new St.BoxLayout({vertical: true, x_expand: true, y_align: Clutter.ActorAlign.CENTER});
            left.add_child(label('In the workshop', 'hv-tile-label'));
            this._name = ellipsize(label('', 'hv-project-name-md'));
            left.add_child(this._name);
            this._meta = ellipsize(label('', 'hv-small'));
            left.add_child(this._meta);
            this.actor.add_child(left);
            this._next = ellipsize(label('', 'hv-small', {x_align: Clutter.ActorAlign.END, y_align: Clutter.ActorAlign.CENTER}));
            this._next.set_width(130);
            this.actor.add_child(this._next);
            return;
        }
        if (slot === 'square') {
            this.actor.add_child(label('Project', 'hv-tile-label'));
            this._name = ellipsize(label('', 'hv-project-name-sm'));
            this.actor.add_child(this._name);
            this._meta = ellipsize(label('', 'hv-small'));
            this.actor.add_child(this._meta);
            return;
        }
        this.actor.add_child(label('In the workshop', 'hv-tile-label'));
        this._name = ellipsize(label('', hero ? 'hv-project-name-xl' : 'hv-project-name-md'));
        this.actor.add_child(this._name);
        this._meta = ellipsize(label('', 'hv-small'));
        this.actor.add_child(this._meta);
        this._commit = label('', 'hv-project-line');
        this._commit.clutter_text.line_wrap = true;
        this._commit.clutter_text.ellipsize = 3;
        this.actor.add_child(this._commit);
        this._next = label('', 'hv-project-next');
        this._next.clutter_text.line_wrap = true;
        this._next.clutter_text.ellipsize = 3;
        this.actor.add_child(this._next);
        if (hero) {
            const row = new St.BoxLayout({y_expand: true, y_align: Clutter.ActorAlign.END});
            this._flow = label('', 'hv-small', {x_expand: true, y_align: Clutter.ActorAlign.CENTER});
            row.add_child(this._flow);
            this._open = textButton('Open in editor', 'hv-chip-accent', () => this.send({t: 'open_project'}));
            row.add_child(this._open);
            this.actor.add_child(row);
        }
    }

    update(f) {
        const p = f.project;
        if (!p)
            return;
        const dirty = p.dirty ? `${p.dirty} changed` : 'clean';
        const meta = [p.branch, dirty].filter(Boolean).join(' · ');
        if (this._name && this._name.text !== p.name) this._name.text = p.name;
        if (this._meta && this._meta.text !== meta) this._meta.text = meta;
        if (this._commit)
            this._commit.text = p.commit ? `Last: ${p.commit} · ${ago(p.commit_ts)}` : 'No commits yet';
        if (this._next) {
            const next = p.next ? `Next: ${p.next}` : '';
            if (this.slot === 'wide') this._next.text = next || (p.commit ? `Last: ${p.commit}` : '');
            else this._next.text = next;
        }
        if (this._flow) {
            const fl = f.category === 'work' ? flow(f.focus_secs || 0) : '';
            this._flow.text = fl ? `In flow ${fl}` : '';
        }
        if (this._open)
            this._open.visible = !!f.editor;
    }
}
