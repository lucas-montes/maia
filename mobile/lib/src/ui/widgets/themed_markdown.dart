import 'package:flutter_markdown_plus/flutter_markdown_plus.dart';
import 'package:material_ui/material_ui.dart';

import '../theme_extensions.dart';

/// [MarkdownBody] styled from the app's `material_ui` theme.
///
/// flutter_markdown_plus derives its default style sheet from
/// `package:flutter/material`'s `Theme`, which this app never sets (it uses
/// `material_ui`), so it falls back to a light theme: black text that is
/// unreadable on the dark background. Every style is passed explicitly here,
/// coloured by palette role so the preview follows the chosen palette:
/// headings, links and bullets in the accent, bold in the warning colour,
/// code in the success colour and quotes muted.
final class ThemedMarkdownBody extends StatelessWidget {
  final String data;
  final bool selectable;

  const ThemedMarkdownBody({
    super.key,
    required this.data,
    this.selectable = false,
  });

  @override
  Widget build(BuildContext context) {
    return MarkdownBody(
      data: data,
      selectable: selectable,
      styleSheet: _styleSheet(Theme.of(context)),
    );
  }

  static MarkdownStyleSheet _styleSheet(ThemeData theme) {
    final scheme = theme.colorScheme;
    final status = theme.extension<MaiaColors>();
    final strongColor = status?.warning ?? scheme.primary;
    final codeColor = status?.success ?? scheme.onSurface;
    final text = theme.textTheme;
    final body = (text.bodyMedium ?? const TextStyle(fontSize: 14)).copyWith(
      color: scheme.onSurface,
    );
    TextStyle heading(TextStyle? style) =>
        (style ?? body).copyWith(color: scheme.primary);
    final divider = scheme.outlineVariant;

    return MarkdownStyleSheet(
      a: body.copyWith(
        color: scheme.primary,
        decoration: TextDecoration.underline,
      ),
      p: body,
      code: body.copyWith(
        color: codeColor,
        fontFamily: 'monospace',
        fontSize: (body.fontSize ?? 14) * 0.85,
        backgroundColor: scheme.surfaceContainerHighest,
      ),
      h1: heading(text.headlineSmall),
      h2: heading(text.titleLarge),
      h3: heading(text.titleMedium),
      h4: heading(text.bodyLarge),
      h5: heading(text.bodyLarge),
      h6: heading(text.bodyLarge),
      em: const TextStyle(fontStyle: FontStyle.italic),
      strong: TextStyle(fontWeight: FontWeight.bold, color: strongColor),
      del: const TextStyle(decoration: TextDecoration.lineThrough),
      blockquote: body.copyWith(color: scheme.onSurfaceVariant),
      img: body,
      checkbox: body.copyWith(color: scheme.primary),
      listBullet: body.copyWith(color: scheme.primary),
      tableHead: body.copyWith(fontWeight: FontWeight.w600),
      tableBody: body,
      tableBorder: TableBorder.all(color: divider),
      blockquoteDecoration: BoxDecoration(
        color: scheme.surfaceContainerHighest,
        borderRadius: BorderRadius.circular(3),
        border: Border(left: BorderSide(color: scheme.primary, width: 3)),
      ),
      codeblockDecoration: BoxDecoration(
        color: scheme.surfaceContainerHighest,
        borderRadius: BorderRadius.circular(2),
      ),
      horizontalRuleDecoration: BoxDecoration(
        border: Border(top: BorderSide(width: 1, color: divider)),
      ),
    );
  }
}
