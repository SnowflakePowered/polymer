import { QmlComponent } from "../engine/builder";
import { QObject } from "../engine/object";

/** Qt.labs.qmlmodels `DelegateChoice`: a delegate used for rows whose role value or index matches. */
export class DelegateChoice extends QObject {
  static override readonly properties: typeof QObject.properties = {
    roleValue: { type: "var" }, row: { type: "int", value: -1 }, column: { type: "int", value: -1 }, index: { type: "int", value: -1 }, delegate: { type: "Component", value: null },
  };
  static readonly defaultComponent = "delegate";

  matches(value: unknown, index: number) {
    const roleValue = this.property("roleValue")!.peek(), wanted = [this.property("index")!.peek(), this.property("row")!.peek()].find(item => item !== -1);
    return (roleValue === undefined || roleValue == value) && (wanted === undefined || wanted === index);
  }
}
QObject.install(DelegateChoice);

/** Qt.labs.qmlmodels `DelegateChooser`: a delegate that creates each row from the first matching `DelegateChoice`. */
export class DelegateChooser extends QmlComponent {
  static override readonly properties: typeof QObject.properties = { role: { type: "string" }, choices: { type: "list" } };

  override adopt(child: QObject) {
    if (child instanceof DelegateChoice) this.property("choices")!.store([...this.property("choices")!.peek() as DelegateChoice[], child]);
    else super.adopt(child);
  }

  override create(parent: QObject | null, model: QObject | null = null, configure?: (object: QObject) => void) {
    const record = model as unknown as Record<string, unknown> | null, role = this.property("role")!.peek() as string;
    const data = record?.modelData as Record<string, unknown> | null | undefined, value = role ? record?.[role] ?? data?.[role] : undefined;
    const choices = this.property("choices")!.peek() as DelegateChoice[], index = Number(record?.index ?? -1);
    const delegate = (choices.find(choice => choice.matches(value, index)) ?? choices[0])?.property("delegate")!.peek();
    return delegate instanceof QmlComponent ? delegate.create(parent, model, configure) : new QObject();
  }
}
QObject.install(DelegateChooser);
