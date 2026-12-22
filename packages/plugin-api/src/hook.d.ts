/**
 * The API a hook script receives inside the emulator process. A plugin lists the hook function in
 * `hooks.scripts`; the function is sent as source text, so it cannot capture anything from the
 * plugin module.
 */

export type NativeType = "void" | "bool" | "i32" | "u32" | "pointer";

export type PromptButton = { label: string, role: string | null };

export type PromptRequest = {
    kind: "keyboard" | "message",
    title: string,
    text: string,
    initialText?: string,
    maxLength?: number | null,
    error: string | null,
    buttons: PromptButton[],
};

export type PromptReply = { button: number | null, text?: string | null };

/** Receives the hooked call's arguments; return a value, a promise of one, or `Hook.next` to run the original. */
export type Interceptor = (args: any[], original: (...args: (number | boolean)[]) => number) => unknown;

export type InterceptOptions = { pump?: number };

/** A Java object a `Hook.java` call returned, kept alive until it is released. */
export type JavaObject = { readonly handle: number };

/** A class name, such as `org.example.NativeLibrary`, for a static member; or an object for an instance member. */
export type JavaTarget = string | JavaObject;

export type JavaValue = boolean | number | string | number[] | JavaObject | null | undefined;

/**
 * Calls into the emulator's Java code, loading classes through the emulator's own class loader. Arguments
 * and results convert by the JNI signature: primitives as numbers and booleans, `String` as a string,
 * `int[]` and `float[]` from arrays, and any other object as a `JavaObject`. A Java exception throws.
 */
export type HookJava = {
    call(target: JavaTarget, method: string, signature: string, ...args: JavaValue[]): any,
    field(target: JavaTarget, name: string, signature: string): any,
    /**
     * Calls the JNI function at `address`, such as a `Java_…` export found with `symbol`, as a static native
     * method of `signature`: with the calling thread's `JNIEnv` and no class. At most six arguments, none a
     * float or double. This reaches native methods whose Java declarations a release build stripped.
     */
    native(address: number, signature: string, ...args: JavaValue[]): any,
    release(object: JavaObject): void,
};

/**
 * The session's virtual pads and Polymer's hotkey keys, in Android's vocabulary: `KeyEvent` keycodes and
 * `MotionEvent` axes. Sticks run from -1 to 1 with down positive, triggers from 0 to 1. A pointer runs
 * from -1 to 1 on each axis with up positive.
 */
export type HookInputEvent =
    | { kind: "button", player: number, keyCode: number, down: boolean }
    | { kind: "axis", player: number, axis: number, value: number }
    | { kind: "pointer", player: number, x: number, y: number }
    | { kind: "key", code: string, keyCode: number, down: boolean };

export type HookApi = {
    module(name?: string): number,
    symbol(module: number, name: string): number,
    vtables(module: number, typeName: string): { offset: number, address: number }[],
    read(address: number, type: NativeType): number,
    write(address: number, type: NativeType, value: number | boolean): void,
    readUtf8(address: number, length?: number): string,
    readUtf16(address: number, length?: number): string,
    alloc(size: number): number,
    free(address: number): void,
    utf8(text: string): number,
    utf16(text: string): number,
    call(address: number, returns: "void", ...args: (number | boolean)[]): undefined,
    call(address: number, returns: "bool", ...args: (number | boolean)[]): boolean,
    call(address: number, returns: "i32" | "u32" | "pointer", ...args: (number | boolean)[]): number,
    /**
     * Calls a function that returns an object by value into `result`: through x8 on arm64, as the first
     * argument elsewhere. MSVC member functions take it after `this`; pass it explicitly with `call`.
     */
    callStruct(address: number, result: number, ...args: (number | boolean)[]): void,
    /** Atomically adds `delta` to the 32-bit integer at `address` and returns its previous value. */
    atomicAdd(address: number, delta: number): number,
    intercept(address: number, params: NativeType[], returns: NativeType, callback: Interceptor, options?: InterceptOptions): boolean,
    /** Returns a native function pointer that runs `callback`, for APIs that take one such as `SetTimer`. */
    callback(params: NativeType[], returns: NativeType, callback: Interceptor): number,
    patch(slot: number, params: NativeType[], returns: NativeType, callback: Interceptor, options?: InterceptOptions): boolean,
    thread(task: () => unknown): void,
    /** Runs `task` on the main thread through the main dispatch queue. macOS only. */
    main?(task: () => void): void,
    prompt(request: PromptRequest): Promise<PromptReply>,
    log(message: string): void,
    /** Android only. */
    java?: HookJava,
    /** Delivers each input event to `handler`, on the input thread. Android only. */
    input?(handler: (event: HookInputEvent) => void): void,
    readonly next: symbol,
    readonly platform: { os: "windows" | "macos" | "linux" | "android", arch: "x86_64" | "aarch64" },
};

/** The script's end of a plugin `Channel`, passed when the plugin lists `{ script, channel }`. */
export type HookChannel = {
    /** Answers the plugin's `channel.request` calls; one request is handled at a time. */
    handle(handler: (request: Uint8Array) => Uint8Array | void | Promise<Uint8Array | void>): void,
};

export type HookScript = (hook: HookApi, channel?: HookChannel) => void;
