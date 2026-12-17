Mem Reduct Fast 3.5.2.1  |  Windows x64
Неофициальная версия Mem Reduct 3.5.2. Изменена 17 декабря 2026 года.

1. Распакуйте всю папку MemReductFast в каталог, доступный для записи.
2. Для очистки запустите memreduct-fast.exe от имени администратора.
3. Нажмите «Очистить память». В окне появятся этап, затем результат и время.
4. Клавиша F2 открывает настройки. «Файл» → «Выйти» завершает программу.

В стандартном режиме очищаются рабочие наборы процессов, системный файловый
кеш и резервные страницы приоритета 0. Более тяжёлые операции включаются
вручную. Очистка может временно замедлить другие приложения. Прирост
доступной памяти зависит от текущей нагрузки и может быть нулевым.

Файл portable.dat включает хранение настроек рядом с программой в
memreduct-fast.ini. Автоочистка изначально выключена. После её включения
между попытками проходит не менее минуты. Обновления проверяются вручную
через страницу выпусков. Эта сборка не подписана.

English
Extract the whole folder to a writable directory. Run memreduct-fast.exe
as administrator for cleanup. Press F2 to select regions. File > Exit
stops after the current operation. Cleanup may slow other applications.
The display shows the observed change in available system memory.

Исходники этой сборки / Source
https://github.com/Ryydflw/memreduct-fast/tree/v3.5.2.1

Выпуски / Releases
https://github.com/Ryydflw/memreduct-fast/releases

Оригинал / Upstream
https://github.com/henrypp/memreduct/releases/tag/v.3.5.2

Mem Reduct (c) 2011-2025 Henry++
routine (c) 2012-2025 Henry++
Mem Reduct Fast modifications (c) 2026 Ryydflw
GNU GPL version 3. See License.txt.
