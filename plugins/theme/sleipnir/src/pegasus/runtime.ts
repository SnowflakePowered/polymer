import { AnchorAnimation, AnchorChanges, PropertyChanges, State, Transition } from "../animation/states";
import { Animation, Behavior, ColorAnimation, NumberAnimation, ParallelAnimation, PauseAnimation, PropertyAction, PropertyAnimation, RotationAnimation, ScriptAction, SequentialAnimation, SmoothedAnimation, SpringAnimation } from "../animation/animation";
import { Easing } from "../animation/easing";
import { Builder } from "../engine/builder";
import { Context } from "../engine/context";
import { Engine, type ThemeSource } from "../engine/engine";
import type { QObjectType } from "../engine/file";
import { QObject } from "../engine/object";
import { QtGlobal } from "../engine/qt";
import { FocusManager } from "../input/focus";
import { KeyNavigation, Keys } from "../input/keys";
import { Blend, BorderImage, BrightnessContrast, ColorOverlay, Desaturate, DropShadow, FastBlur, GaussianBlur, Glow, OpacityMask, RecursiveBlur, RectangularGlow } from "../items/effects";
import { Flickable } from "../items/flickable";
import { Image } from "../items/image";
import { Loader, Repeater } from "../items/loader";
import { MediaPlayer, Playlist, PlaylistItem, SoundEffect, Video, VideoOutput } from "../items/media";
import { DragHandler, HoverHandler, MouseArea, TapHandler } from "../items/mouse";
import { ItemModel, ListElement, ListModel } from "../models/listmodel";
import { AllOf, AnyOf, ExpressionFilter, ExpressionRole, FilterSorter, IndexFilter, RangeFilter, RegExpFilter, RoleSorter, ExpressionSorter, SortFilterProxyModel, StringSorter, ValueFilter } from "../models/proxy";
import { GridView } from "../views/gridview";
import { AutoScroll, HorizontalSwipeArea } from "./qmlutils";
import { FocusScope, Item } from "../items/item";
import { ConicalGradient, Gradient, GradientStop, LinearGradient, RadialGradient, Rectangle } from "../items/shapes";
import { Column, Flow, Grid, Row } from "../items/positioners";
import { ColumnLayout, GridLayout, LayoutAttached, RowLayout } from "../items/layouts";
import { Binding, ComponentAttached, Connections, FontLoader, Timer } from "../items/support";
import { Canvas } from "../items/canvas";
import { ShaderEffectSource } from "../items/mirror";
import { ShaderEffect } from "../items/shader";
import { AnimatedSprite } from "../items/sprite";
import { AngleDirection, Emitter, ImageParticle, ItemParticle, ParticleSystem, PointDirection, Wander } from "../items/particles";
import { GraphicsInfo, Screen, Window } from "../items/window";
import { DelegateChoice, DelegateChooser } from "../views/chooser";
import { Matrix4x4, Rotation, Scale, Translate } from "../items/transforms";
import { Font, IntValidator, Text, TextEdit, TextInput, TextMetrics } from "../items/text";
import { ListView } from "../views/listview";
import { ViewSection } from "../views/section";
import { Path, PathAttribute, PathLine, PathPercent, PathQuad, PathView } from "../views/pathview";
import type { PegasusApi } from "./api";
import { PegasusInternal } from "./internal";
import { XmlHttpRequest } from "./xhr";



const BUILTINS: Readonly<Record<string, QObjectType>> = {
  QtObject: QObject, Item, FocusScope, Rectangle, Text, Image, AnimatedImage: Image, Column, Row, Grid, Flow, Gradient, GradientStop,
  PathView, Path, PathLine, PathQuad, PathCubic: PathLine, PathAttribute, PathPercent, ListView, Keys, Component: ComponentAttached,
  Timer, FontLoader, Animation, NumberAnimation, PropertyAnimation, ColorAnimation, PauseAnimation, SequentialAnimation, ParallelAnimation,
  Behavior, State, PropertyChanges, AnchorChanges, Transition, AnchorAnimation, Easing, Font, MouseArea,
  Animator: Animation, RotationAnimator: NumberAnimation, OpacityAnimator: NumberAnimation, ScaleAnimator: NumberAnimation, XAnimator: NumberAnimation, YAnimator: NumberAnimation,
  LinearGradient, AutoScroll, HorizontalSwipeArea, Flickable, GridView, Repeater, Loader, ListModel, ListElement, ObjectModel: ItemModel,
  SortFilterProxyModel, ValueFilter, RegExpFilter, RangeFilter, IndexFilter, ExpressionFilter, AllOf, AnyOf, RoleSorter, StringSorter,
  ColorOverlay, OpacityMask, DropShadow, Glow, RectangularGlow, FastBlur, GaussianBlur, Desaturate, BrightnessContrast, BorderImage,
  RowLayout, ColumnLayout, GridLayout, Layout: LayoutAttached, ViewSection, Matrix4x4, Rotation, Scale, Translate, TextMetrics, PlaylistItem, ExpressionSorter, Connections,
  Video, Audio: MediaPlayer, MediaPlayer, SoundEffect, VideoOutput, TextInput, IntValidator, Playlist, KeyNavigation,
  SmoothedAnimation, SpringAnimation, RotationAnimation, PropertyAction, ScriptAction, Blend, RadialGradient, ConicalGradient, ShaderEffectSource, ShaderEffect, Canvas,
  AnimatedSprite, TextEdit, Binding, ExpressionRole, DelegateChooser, DelegateChoice, Window, Screen, GraphicsInfo, HoverHandler,
  ParticleSystem, Emitter, ImageParticle, ItemParticle, AngleDirection, PointDirection, Wander,
  TapHandler, DragHandler, RecursiveBlur, FilterSorter,
};

/** Loads and runs one Pegasus theme's `theme.qml` inside a host element. */
export class PegasusRuntime {
  readonly root = new Item();
  private theme: Item | null = null;
  private internal: PegasusInternal | null = null;
  private readonly batteryUpdates = new AbortController();

  constructor(host: HTMLElement, private source: ThemeSource, private api: PegasusApi) {
    QtGlobal.install();
    host.appendChild(this.root.node);
    this.resize(window.innerWidth, window.innerHeight);
  }

  resize(width: number, height: number) {
    Object.assign(this.root, { width, height });
    Screen.resize(width, height);
    Window.resize(this.root, width, height);
  }

  start() {
    const root = this.root;
    const engine = new Engine(this.source, new Map(Object.entries(BUILTINS)), {
      api: this.api, Api: this.api, Internal: this.internal = new PegasusInternal(), Qt: QtGlobal.create("windows"), qsTr: (text: string) => text, qsTranslate: (_context: string, text: string) => text,
      QT_TR_NOOP: (text: string) => text, XMLHttpRequest: XmlHttpRequest.of(path => engine.text(path) ?? null), globalFonts: { sans: "Roboto", condensed: "Roboto Condensed" }, vpx: (value: number) => value * Math.min(root.width / 1280, root.height / 720),
      global: {
        get winScale() { return Math.min(root.width / 1280, root.height / 720); },
        fonts: { sans: "Roboto", sansBold: "Roboto", condensed: "Roboto Condensed", condensedBold: "Roboto Condensed", mono: "monospace" },
      },
    });
    const file = engine.file("theme.qml");
    if (!file) throw new Error("This Pegasus theme has no theme.qml");
    const context = new Context(file, null), builder = new Builder(engine);
    const theme = builder.instantiate(file.document.root, context, root);
    if (!(theme instanceof Item)) throw new Error("The root of theme.qml is not an Item");
    for (const size of ["width", "height"]) theme.property(size)!.bind(() => root.property(size)!.get(), "window");
    this.theme = theme;
    builder.finish();
    theme.focus = true;
    window.Polymer.sys.addEventListener("systembatterychanged", event => this.api.updateBattery(event.detail), { signal: this.batteryUpdates.signal });
  }

  dispose() {
    this.batteryUpdates.abort();
    this.theme?.destroy();
    this.theme = null;
    this.internal?.dispose();
    this.internal = null;
    FocusManager.reset();
  }
}
