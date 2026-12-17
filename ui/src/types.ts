// 保存形式（sd-core/src/model.rs）と同じ形の型。値の正しさは中核（Rust）が確かめる。

export type Sizing = { fixed: number } | "hug" | "fill";
export type Axis = "horizontal" | "vertical";
export type MainAlign = "start" | "center" | "end" | "space_between";
/** `#rrggbb` または `#rrggbbaa` */
export type Color = string;

export interface GradientStop {
  color: Color;
  /** 0〜1 */
  position: number;
}
export interface LinearGradient {
  angle: number;
  stops: GradientStop[];
}
export type Paint = Color | { linear_gradient: LinearGradient };

export interface Border {
  width: number;
  color: Color;
}
export interface Shadow {
  x?: number;
  y?: number;
  blur?: number;
  color: Color;
}
export interface Padding {
  top?: number;
  right?: number;
  bottom?: number;
  left?: number;
}
export type Layout =
  | { mode: "free" }
  | { mode: "stack"; direction: Axis; spacing?: number; padding?: Padding; align?: MainAlign };

export type ExposeTarget = "text" | "image" | "visible" | "enabled" | "clicked" | "value";
/** アプリとの接点 1つ。`name` は書き出すコンポーネントのプロパティ名（コールバック名）。 */
export interface Expose {
  target: ExposeTarget;
  name: string;
}
/** 要素で公開できる対象（WASM の `exposeTargets` が返す形） */
export interface ExposeOption {
  target: ExposeTarget;
  label: string;
  kind: "in" | "in-out" | "callback";
  type: string;
}

interface Base {
  id: string;
  name?: string;
  expose?: Expose[];
  /** 共有スタイルを使う値: 値の場所（`fill`、`parts.body.fill`、`states.hover.body.fill` など）→ スタイルの ID */
  style_refs?: Record<string, string>;
  x?: number;
  y?: number;
  width: Sizing;
  height: Sizing;
  opacity?: number;
}
export interface Shape {
  fill?: Paint;
  corner_radius?: number;
  border?: Border;
  shadow?: Shadow;
}
export interface FrameNode extends Base, Shape {
  type: "frame";
  clip?: boolean;
  layout?: Layout;
  children: Node[];
}
export interface RectNode extends Base, Shape {
  type: "rect";
}
export interface TextNode extends Base {
  type: "text";
  text: string;
  font_size: number;
  font_weight?: number;
  color: Color;
  wrap?: boolean;
  align?: "left" | "center" | "right";
}
export interface ImageNode extends Base {
  type: "image";
  src: string;
  fit?: "fill" | "contain" | "cover";
}
export type WidgetKind = "button" | "switch" | "checkbox" | "text_input" | "slider";
/** 部位の見た目。省いた値は通常の見た目（または部品の既定値）を使う。 */
export interface PartStyle {
  fill?: Paint;
  corner_radius?: number;
  border?: Border;
  shadow?: Shadow;
  color?: Color;
  font_size?: number;
  font_weight?: number;
  size?: number;
  stroke_width?: number;
}
export interface WidgetNode extends Base {
  type: "widget";
  widget: WidgetKind;
  parts?: Record<string, PartStyle>;
  states?: Record<string, Record<string, PartStyle>>;
  text?: string;
  placeholder?: string;
  checked?: boolean;
  min?: number;
  max?: number;
  value?: number;
  enabled?: boolean;
  padding?: Padding;
}
export type Node = FrameNode | RectNode | TextNode | ImageNode | WidgetNode;

/** 共有スタイル。値は「テーマ名 → 値」で、今は `default` だけ。 */
export interface Style<V> {
  id: string;
  /** 書き出すときの名前（`<文書名>Styles.<name>`） */
  name: string;
  values: { default: V };
}
export interface TextStyleValue {
  font_size: number;
  font_weight?: number;
}
export type ColorStyle = Style<Paint>;
export type TextStyle = Style<TextStyleValue>;
export interface Styles {
  colors?: ColorStyle[];
  texts?: TextStyle[];
}

export interface Doc {
  version: number;
  name: string;
  font_family?: string;
  /** 利用者が加えたフォントファイル（文書からの相対パス） */
  fonts?: string[];
  styles?: Styles;
  root: FrameNode;
}

/** 文書の名前とフォント（中核の documentInfo / setInfo の形）。 */
export interface DocInfo {
  name: string;
  font_family: string | null;
  fonts: string[];
}

export const isFixed = (s: Sizing): s is { fixed: number } => typeof s === "object";
export const children = (n: Node): Node[] => (n.type === "frame" ? n.children : []);
export const layoutOf = (n: Node): Layout => (n.type === "frame" && n.layout) || { mode: "free" };
