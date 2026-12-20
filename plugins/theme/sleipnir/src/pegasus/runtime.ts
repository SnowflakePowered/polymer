import { AnchorAnimation, AnchorChanges, PropertyChanges, State, Transition } from "../animation/states";
import { Animation, Behavior, ColorAnimation, NumberAnimation, ParallelAnimation, PauseAnimation, PropertyAnimation, SequentialAnimation } from "../animation/animation";
import { Easing } from "../animation/easing";
import { Builder } from "../engine/builder";
import { Context } from "../engine/context";
import { Engine, type ThemeSource } from "../engine/engine";
import type { QObjectType } from "../engine/file";
import { QObject } from "../engine/object";
import { QtGlobal } from "../engine/qt";
import { FocusManager } from "../input/focus";
import { KeyNavigation, Keys } from "../input/keys";
import { BorderImage, BrightnessContrast, ColorOverlay, Desaturate, DropShadow, FastBlur, GaussianBlur, Glow, OpacityMask, RectangularGlow } from "../items/effects";
import { Flickable } from "../items/flickable";
import { Image } from "../items/image";
import { Loader, Repeater } from "../items/loader";
import { MediaPlayer, Playlist, SoundEffect, Video, VideoOutput } from "../items/media";
import { MouseArea } from "../items/mouse";
import { ItemModel, ListElement, ListModel } from "../models/listmodel";
import { AllOf, AnyOf, ExpressionFilter, IndexFilter, RangeFilter, RegExpFilter, RoleSorter, SortFilterProxyModel, StringSorter, ValueFilter } from "../models/proxy";
import { GridView } from "../views/gridview";
import { AutoScroll, HorizontalSwipeArea } from "./qmlutils";
import { FocusScope, Item } from "../items/item";
import { Gradient, GradientStop, LinearGradient, Rectangle } from "../items/shapes";
import { Column, Flow, Grid, Row } from "../items/positioners";
import { ColumnLayout, GridLayout, LayoutAttached, RowLayout } from "../items/layouts";
import { ComponentAttached, FontLoader, Timer } from "../items/support";
import { Font, Text, TextInput } from "../items/text";
import { ListView } from "../views/listview";
import { ViewSection } from "../views/section";
import { Path, PathAttribute, PathLine, PathPercent, PathQuad, PathView } from "../views/pathview";
import type { PegasusApi } from "./api";



const BUILTINS: Readonly<Record<string, QObjectType>> = {
  QtObject: QObject, Item, FocusScope, Rectangle, Text, Image, AnimatedImage: Image, Column, Row, Grid, Flow, Gradient, GradientStop,
  PathView, Path, PathLine, PathQuad, PathCubic: PathLine, PathAttribute, PathPercent, ListView, Keys, Component: ComponentAttached,
  Timer, FontLoader, Animation, NumberAnimation, PropertyAnimation, ColorAnimation, PauseAnimation, SequentialAnimation, ParallelAnimation,
  Behavior, State, PropertyChanges, AnchorChanges, Transition, AnchorAnimation, Easing, Font, MouseArea,
  Animator: Animation, RotationAnimator: NumberAnimation, OpacityAnimator: NumberAnimation, ScaleAnimator: NumberAnimation, XAnimator: NumberAnimation, YAnimator: NumberAnimation,
  LinearGradient, AutoScroll, HorizontalSwipeArea, Flickable, GridView, Repeater, Loader, ListModel, ListElement, ObjectModel: ItemModel,
  SortFilterProxyModel, ValueFilter, RegExpFilter, RangeFilter, IndexFilter, ExpressionFilter, AllOf, AnyOf, RoleSorter, StringSorter,
  ColorOverlay, OpacityMask, DropShadow, Glow, RectangularGlow, FastBlur, GaussianBlur, Desaturate, BrightnessContrast, BorderImage,
  RowLayout, ColumnLayout, GridLayout, Layout: LayoutAttached, ViewSection,
  Video, Audio: MediaPlayer, MediaPlayer, SoundEffect, VideoOutput, TextInput, Playlist, KeyNavigation,
};

/** Loads and runs one Pegasus theme's `theme.qml` inside a host element. */
export class PegasusRuntime {
  readonly root = new Item();
  private theme: Item | null = null;

  constructor(host: HTMLElement, private source: ThemeSource, private api: PegasusApi) {
    QtGlobal.install();
    host.appendChild(this.root.node);
    this.resize(window.innerWidth, window.innerHeight);
  }

  resize(width: number, height: number) {
    Object.assign(this.root, { width, height });
  }

  start() {
    const root = this.root;
    const engine = new Engine(this.source, new Map(Object.entries(BUILTINS)), {
      api: this.api, Api: this.api, Qt: QtGlobal.create("windows"), qsTr: (text: string) => text, qsTranslate: (_context: string, text: string) => text,
      QT_TR_NOOP: (text: string) => text, globalFonts: { sans: "Roboto", condensed: "Roboto Condensed" }, vpx: (value: number) => value * Math.min(root.width / 1280, root.height / 720),
    });
    const file = engine.file("theme.qml");
    if (!file) throw new Error("This Pegasus theme has no theme.qml");
    const context = new Context(file, null), builder = new Builder(engine);
    const theme = builder.instantiate(file.document.root, context, root);
    context.contextObject = theme;
    if (!(theme instanceof Item)) throw new Error("The root of theme.qml is not an Item");
    for (const size of ["width", "height"]) theme.property(size)!.bind(() => root.property(size)!.get(), "window");
    this.theme = theme;
    builder.finish();
    theme.focus = true;
  }

  dispose() {
    this.theme?.destroy();
    this.theme = null;
    FocusManager.reset();
  }
}
