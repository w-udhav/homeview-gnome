// Play: time in games today and what you are in right now.
import Clutter from 'gi://Clutter';
import St from 'gi://St';

import {BentoTile, label} from './widgets.js';

const hm = secs => {
    const m = Math.floor(secs / 60);
    return m >= 60 ? `${Math.floor(m / 60)}h ${String(m % 60).padStart(2, '0')}m` : `${m}m`;
};

export class PlayTile extends BentoTile {
    constructor(opts) {
        super('play', opts);
        this._secs = 0;
    }

    build(slot) {
        this._big = this._cap = this._sub = null;
        const big = slot === 'hero' ? 'hv-big-num' : 'hv-big-num-md';
        if (slot === 'wide') {
            this.actor.orientation = Clutter.Orientation.HORIZONTAL;
            this.actor.add_style_class_name('hv-gap12');
            const left = new St.BoxLayout({orientation: Clutter.Orientation.VERTICAL, x_expand: true, y_align: Clutter.ActorAlign.CENTER});
            left.add_child(label('Play', 'hv-tile-label'));
            this._big = label('', big);
            left.add_child(this._big);
            this.actor.add_child(left);
            this._cap = label('', 'hv-small', {x_align: Clutter.ActorAlign.END, y_align: Clutter.ActorAlign.CENTER});
            this.actor.add_child(this._cap);
            return;
        }
        this.actor.add_child(label('Play', 'hv-tile-label'));
        this._big = label('', big);
        this.actor.add_child(this._big);
        this._cap = label('', 'hv-timer-cap');
        this.actor.add_child(this._cap);
    }

    update(f) {
        const inGame = f.category === 'play';
        if (this._big)
            this._big.text = hm(this._secs);
        if (this._cap)
            this._cap.text = inGame ? `IN GAME${f.app ? ` · ${f.app}` : ''}` : 'TODAY IN GAMES';
    }

    updateToday(t) {
        this._secs = (t.minutes?.play || 0) * 60;
        if (this.f)
            this.update(this.f);
    }
}
