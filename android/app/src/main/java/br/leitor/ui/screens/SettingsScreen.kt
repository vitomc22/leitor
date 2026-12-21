package br.leitor.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import br.leitor.ui.ReaderPrefs
import br.leitor.ui.components.LuminaIcons
import br.leitor.ui.theme.LocalLuminaPalette
import br.leitor.ui.theme.PlusJakartaSans
import br.leitor.ui.theme.ReaderThemeMode

@Composable
fun SettingsScreen(
    prefs: ReaderPrefs,
    assetsReady: Boolean,
    onUpdatePrefs: ((ReaderPrefs) -> ReaderPrefs) -> Unit,
    onRefreshCovers: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val p = LocalLuminaPalette.current

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 28.dp, vertical = 24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Column(
            modifier = Modifier.widthIn(max = 600.dp).fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(20.dp),
        ) {
            Text(
                text = "Ajustes",
                fontFamily = PlusJakartaSans,
                fontWeight = FontWeight.SemiBold,
                fontSize = 28.sp,
                color = p.onSurface,
            )

            // Aparência
            SettingsCard(title = "APARÊNCIA") {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    ReaderThemeMode.entries.forEach { t ->
                        val active = prefs.theme == t
                        Box(
                            modifier = Modifier
                                .weight(1f)
                                .clip(RoundedCornerShape(8.dp))
                                .background(if (active) p.primaryContainer else p.surfaceContainer)
                                .clickable { onUpdatePrefs { it.copy(theme = t) } }
                                .padding(vertical = 10.dp),
                            contentAlignment = Alignment.Center,
                        ) {
                            Text(
                                text = t.label,
                                fontFamily = PlusJakartaSans,
                                fontWeight = FontWeight.SemiBold,
                                fontSize = 13.sp,
                                color = if (active) p.onPrimaryContainer else p.onSurfaceVariant,
                            )
                        }
                    }
                }
            }

            // Leitura
            SettingsCard(title = "LEITURA") {
                SettingsToggleRow(
                    title = "Duas colunas no modo Editorial (paisagem)",
                    subtitle = "Layout de livro aberto em telas largas",
                    checked = prefs.twoColumnsLandscape,
                    onCheckedChange = { v -> onUpdatePrefs { it.copy(twoColumnsLandscape = v) } },
                )
                SettingsToggleRow(
                    title = "Cortar margens automaticamente no PDF",
                    subtitle = "Maximiza o tamanho do texto na tela",
                    checked = prefs.autoCrop,
                    onCheckedChange = { v -> onUpdatePrefs { it.copy(autoCrop = v) } },
                )
            }

            // Motor offline
            SettingsCard(title = "TRADUÇÃO OFFLINE (EN → PT)") {
                Text(
                    text = if (assetsReady) "Modelo Bergamot e dicionário prontos no aparelho." else "Preparando modelo e dicionário…",
                    fontFamily = PlusJakartaSans,
                    fontSize = 13.sp,
                    color = p.primary,
                )
                SettingsToggleRow(
                    title = "Economizar bateria",
                    subtitle = "Traduzir em segundo plano apenas carregando ou acima de 30%",
                    checked = prefs.batteryGuard,
                    onCheckedChange = { v -> onUpdatePrefs { it.copy(batteryGuard = v) } },
                )
            }

            // Capas
            SettingsCard(title = "CAPAS DA ESTANTE") {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(8.dp))
                        .background(p.surfaceContainer)
                        .clickable(onClick = onRefreshCovers)
                        .padding(horizontal = 14.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Icon(LuminaIcons.Refresh, null, tint = p.primary, modifier = Modifier.size(18.dp))
                    Text(
                        text = "Buscar ou recriar capas ausentes agora",
                        fontFamily = PlusJakartaSans,
                        fontWeight = FontWeight.Medium,
                        fontSize = 14.sp,
                        color = p.onSurface,
                    )
                }
            }
        }
    }
}

@Composable
private fun SettingsCard(title: String, content: @Composable () -> Unit) {
    val p = LocalLuminaPalette.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(p.surfaceLow)
            .padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Text(
            text = title,
            fontFamily = PlusJakartaSans,
            fontWeight = FontWeight.SemiBold,
            fontSize = 11.sp,
            letterSpacing = 1.4.sp,
            color = p.onSurfaceVariant,
        )
        content()
    }
}

@Composable
private fun SettingsToggleRow(
    title: String,
    subtitle: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    val p = LocalLuminaPalette.current
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
            Text(text = title, fontFamily = PlusJakartaSans, fontSize = 14.sp, color = p.onSurface)
            Text(text = subtitle, fontFamily = PlusJakartaSans, fontSize = 12.sp, color = p.outline)
        }
        Switch(
            checked = checked,
            onCheckedChange = onCheckedChange,
            colors = SwitchDefaults.colors(
                checkedThumbColor = p.onPrimary,
                checkedTrackColor = p.primary,
                uncheckedThumbColor = p.outline,
                uncheckedTrackColor = p.surfaceContainer,
            ),
        )
    }
}
