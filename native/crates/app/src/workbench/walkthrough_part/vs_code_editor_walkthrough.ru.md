
## Интерактивный учебник редактора
В этом учебнике можно попробовать инструменты JDE прямо на примерах. Щёлкните по любому фрагменту кода и отредактируйте его. Подробнее о возможностях редактора читайте в [документации VS Code](https://code.visualstudio.com/docs).

* [Несколько курсоров](#несколько-курсоров) — выделяйте прямоугольные блоки, добавляйте курсоры и редактируйте все совпадения сразу.
* [IntelliSense](#intellisense) — получайте подсказки для своего кода и внешних модулей.
* [Действия со строками](#действия-со-строками) — копируйте, перемещайте и удаляйте строки.
* [Переименование символов](#переименование-символов) — меняйте имена сразу во всём проекте.
* [Форматирование](#форматирование) — приводите в порядок весь документ или выделенный фрагмент.
* [Сворачивание кода](#сворачивание-кода) — скрывайте ненужные разделы, чтобы сосредоточиться на текущей задаче.
* [Ошибки и предупреждения](#ошибки-и-предупреждения) — замечайте проблемы по мере ввода.
* [Фрагменты кода](#фрагменты-кода) — вставляйте готовые конструкции.
* [Emmet](#emmet) — используйте сокращения при работе с HTML и CSS.
* [Проверка типов в JavaScript](#проверка-типов-в-javascript) — проверяйте JavaScript с помощью TypeScript без дополнительной настройки.



### Несколько курсоров
Несколько курсоров позволяют редактировать разные части документа одновременно. Попробуйте эти действия в примере ниже.
1. Выделите прямоугольный блок. <span class="mac-only windows-only">Используйте сочетания клавиш kb(cursorColumnSelectDown), kb(cursorColumnSelectRight), kb(cursorColumnSelectUp) и kb(cursorColumnSelectLeft). Также можно выделить текст мышью.</span> Удерживайте <span class="shortcut mac-only">`⇧⌥`</span><span class="shortcut windows-only linux-only">`Shift+Alt`</span> при выделении или перетащите указатель средней кнопкой мыши.
2. Добавьте курсор строкой выше с помощью kb(editor.action.insertCursorAbove) или строкой ниже с помощью kb(editor.action.insertCursorBelow). Чтобы поставить курсор в произвольном месте, используйте <span class="shortcut"><span class="multi-cursor-modifier"></span>+щелчок</span>.
3. Выделите строку, например `background-color`, и нажмите kb(editor.action.selectHighlights). Появятся курсоры на всех совпадениях. Начните вводить текст, чтобы изменить их одновременно.

Другие действия с курсорами вы найдёте в меню выделения и в [справочнике по сочетаниям клавиш](command:workbench.action.keybindingsReference).

```css
#p1 {background-color: #ff0000;}                /* red in HEX format */
#p2 {background-color: hsl(120, 100%, 50%);}    /* green in HSL format */
#p3 {background-color: rgba(0, 4, 255, 0.733);} /* blue with alpha channel in RGBA format */
```

> **Совет по CSS.** Рядом с кодом отображаются образцы цветов. Нажмите на образец, чтобы открыть палитру и изменить цвет. Наведите указатель на селектор, например `#p1`, чтобы посмотреть, как он выглядит в HTML.

### IntelliSense

В JDE уже есть IntelliSense для JavaScript и TypeScript. В примере ниже поставьте курсор сразу после точки и нажмите kb(editor.action.triggerSuggest). В списке появятся подсказки из Canvas API.

```js
const canvas = document.querySelector('canvas');
const context = canvas.getContext('2d');

context.strokeStyle = 'blue';
context.
```

> **Совет.** Для других языков поддержку IntelliSense можно добавить с помощью [расширений](command:workbench.extensions.action.showPopularExtensions).


### Действия со строками
Используйте сочетания клавиш, чтобы изменить сразу всю строку.
1. <span class="mac-only windows-only">Скопируйте строку вниз с помощью kb(editor.action.copyLinesDownAction) или вверх с помощью kb(editor.action.copyLinesUpAction).</span><span class="linux-only">Снимите выделение и нажмите kb(editor.action.clipboardCopyAction), чтобы скопировать строку целиком.</span>
2. Переместите строку или выделенный блок вверх с помощью kb(editor.action.moveLinesUpAction) или вниз с помощью kb(editor.action.moveLinesDownAction).
3. Удалите строку целиком с помощью kb(editor.action.deleteLines).

```json
{
	"name": "John",
	"age": 31,
	"city": "New York"
}
```

> **Совет.** Нажмите kb(editor.action.commentLine), чтобы закомментировать код или снять комментарий.



### Переименование символов
Поставьте курсор на имя `Book` и нажмите kb(editor.action.rename). Новое имя появится во всех местах проекта, где используется этот символ. Команда «Переименовать символ» также доступна в контекстном меню.

```js
// Reference the function
new Book("War of the Worlds", "H G Wells");
new Book("The Martian", "Andy Weir");

/**
 * Represents a book.
 *
 * @param {string} title Title of the book
 * @param {string} author Who wrote the book
 */
function Book(title, author) {
	this.title = title;
	this.author = author;
}
```

> **Совет по JSDoc.** IntelliSense использует комментарии JSDoc для подсказок. Наведите указатель на `Book` или создайте новый экземпляр `Book`, чтобы увидеть типы и описание из документации.


### Форматирование
Нажмите kb(editor.action.formatDocument), чтобы отформатировать документ, или kb(editor.action.formatSelection), чтобы изменить только выделенный фрагмент. Обе команды доступны в контекстном меню.

```js
const cars = ["🚗", "🚙", "🚕"];

for (const car of cars){
	// Drive the car
	console.log(`This is the car ${car}`);
}
```

> **Совет.** В [каталоге расширений](command:workbench.extensions.action.showPopularExtensions) есть дополнительные инструменты форматирования. Чтобы автоматически форматировать файл при сохранении, включите `editor.formatOnSave` в [параметрах](command:workbench.action.openGlobalSettings).


### Сворачивание кода
В большом файле удобно скрывать разделы, с которыми вы пока не работаете. Нажмите kb(editor.fold), чтобы свернуть блок под курсором, или kb(editor.unfold), чтобы развернуть его. Можно также нажать стрелку на левом поле редактора. Чтобы свернуть все разделы, нажмите kb(editor.foldAll), а чтобы развернуть — kb(editor.unfoldAll).

```html
<div>
	<header>
		<ul>
			<li><a href=""></a></li>
			<li><a href=""></a></li>
		</ul>
	</header>
	<footer>
		<p></p>
	</footer>
</div>
```

> **Совет.** Редактор распознаёт блоки по отступам, поэтому сворачивание работает в любом языке. Для выбора уровня вложенности используйте сочетания от kb(editor.foldLevel1) до kb(editor.foldLevel5).

### Ошибки и предупреждения
Редактор подчёркивает проблемные места волнистой линией. В примере ниже специально оставлены синтаксические ошибки. Нажимайте kb(editor.action.marker.nextInFiles), чтобы переходить к следующей ошибке и читать пояснения. По мере исправления кода подчёркивания и отметки на полосе прокрутки будут меняться.

```js
// This code has a few syntax errors
Console.log(add(1, 1.5));


function Add(a, b)
	return a + b;
}
```


### Фрагменты кода
Введите `try`, выберите `trycatch` в списке предложений и нажмите kb(insertSnippet), чтобы вставить блок `try` и `catch`. Курсор окажется на слове `error`, и вы сразу сможете его заменить. Если у фрагмента несколько параметров, нажмите kb(jumpToNextSnippetPlaceholder) для перехода к следующему.

```js

```

> **Совет.** В [каталоге расширений](command:workbench.extensions.action.showPopularExtensions) есть готовые фрагменты для разных языков и фреймворков. Можно также [создать собственные фрагменты](command:workbench.action.openSnippets).


### Emmet
Emmet превращает короткие выражения, похожие на селекторы CSS, в готовую разметку. Поставьте курсор в конце примера и выберите в меню «Правка» команду «Emmet: развернуть сокращение».

```html
ul>li.item$*5
```

> **Совет.** Примеры синтаксиса есть в [шпаргалке Emmet](https://docs.emmet.io/cheat-sheet/). Чтобы разворачивать сокращения по клавише `Tab`, включите `emmet.triggerExpansionOnTab` в [параметрах](command:workbench.action.openGlobalSettings). Подробнее читайте в [документации по Emmet](https://code.visualstudio.com/docs/editor/emmet).



### Проверка типов в JavaScript
TypeScript может находить ошибки типов в JavaScript. Для проверки файла добавьте в начале комментарий `// @ts-check`. В этом примере замените им `// @ts-nocheck` и посмотрите, как изменится диагностика.

```js
// @ts-nocheck

let easy = true;
easy = 42;
```

> **Совет.** Чтобы включить проверку для всей рабочей области или приложения, добавьте `"js/ts.implicitProjectConfig.checkJs": true` в параметры рабочей области или пользователя. Для исключения файла используйте `// @ts-nocheck`, а для строки с ожидаемой ошибкой — `// @ts-expect-error`. Подробнее читайте в [документации по JavaScript](https://code.visualstudio.com/docs/languages/javascript).


## Что попробовать дальше
Теперь вы знакомы с основными приёмами редактирования в JDE. Продолжить обучение помогут [документация VS Code](https://code.visualstudio.com/docs), [вводные видео](https://code.visualstudio.com/docs/getstarted/introvideos) и [подборка советов](https://go.microsoft.com/fwlink/?linkid=852118). Вот ещё несколько инструментов, которые можно попробовать прямо сейчас.
- Откройте встроенный терминал с помощью kb(workbench.action.terminal.toggleTerminal) и изучите [его возможности](https://code.visualstudio.com/docs/editor/integrated-terminal).
- Нажмите kb(workbench.view.scm), чтобы перейти к управлению версиями. В [руководстве](https://code.visualstudio.com/docs/editor/versioncontrol) описано, как подготовить изменения, создать коммит, переключить ветку и сравнить версии.
- Откройте каталог расширений с помощью kb(workbench.view.extensions). В [документации](https://code.visualstudio.com/docs/editor/extension-gallery) описано, как найти популярные расширения и отключить установленные.

На этом учебник завершён.

Успехов в работе над проектом! 🎉
