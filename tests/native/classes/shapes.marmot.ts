export type RectShape = { area: float; h: float; kind: "rect"; w: float };

export class Rect implements RectShape {
  readonly kind: "rect" = "rect";
  readonly area: float;
  constructor(readonly w: float, readonly h: float) {
    this.area = w * h;
  }
  scale(k: float): Rect {
    return new Rect(this.w * k, this.h * k);
  }
  describe(): string {
    return `${this.kind} ${this.w.toFixed(1)}x${this.h.toFixed(1)} area ${this.area.toFixed(2)}`;
  }
}
