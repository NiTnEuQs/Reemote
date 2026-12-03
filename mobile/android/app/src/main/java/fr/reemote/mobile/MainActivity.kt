package fr.reemote.mobile

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val store = Store(applicationContext)
        setContent { ReemoteTheme { App(store) } }
    }
}

private data class Session(val handle: Long, val name: String)
private data class PasswordAsk(val machine: Machine, val wake: Boolean, val error: String = "")
private data class Connecting(val machine: Machine, val wake: Boolean)

@Composable
private fun App(store: Store) {
    var machines by remember { mutableStateOf(store.load()) }
    var session by remember { mutableStateOf<Session?>(null) }
    var editing by remember { mutableStateOf<Machine?>(null) }
    var deleting by remember { mutableStateOf<Machine?>(null) }
    var asking by remember { mutableStateOf<PasswordAsk?>(null) }
    var connecting by remember { mutableStateOf<Connecting?>(null) }
    // Mot de passe déjà tapé (id de l'ordinateur, mot de passe, se souvenir) : réutilisé tant que
    // l'app est ouverte, car la clé ne peut être mémorisée qu'après une connexion réussie.
    var typed by remember { mutableStateOf<Triple<String, String, Boolean>?>(null) }
    var failure by remember { mutableStateOf<Pair<String, String>?>(null) }
    val snackbar = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()

    fun update(list: List<Machine>) { machines = list; store.save(list) }
    fun replace(m: Machine) = update(machines.map { if (it.id == m.id) m else it })
    fun toast(msg: String) { scope.launch { snackbar.showSnackbar(msg) } }

    fun connect(m: Machine, wake: Boolean, password: String?, remember: Boolean) {
        connecting = Connecting(m, wake)
        scope.launch {
            val saved = if (password == null) m.saved else null
            val h = withContext(Dispatchers.IO) {
                Core.connect(m.target, password, saved, if (wake) m.mac else null)
            }
            if (connecting == null) { // annulé entre-temps
                if (h != 0L) Core.close(h)
                return@launch
            }
            connecting = null
            when {
                h != 0L -> {
                    typed = null
                    val newSaved = if (remember) Core.credential(h) else null
                    if (!newSaved.contentEquals(m.saved)) replace(m.copy(saved = newSaved))
                    session = Session(h, m.name)
                }
                Core.lastErrorKind() == 1 -> {
                    typed = null
                    if (m.saved != null) replace(m.copy(saved = null))
                    asking = PasswordAsk(m.copy(saved = null), wake, "Mot de passe incorrect.")
                }
                else -> {
                    if (password != null) typed = Triple(m.id, password, remember)
                    failure = "Connexion à « ${m.name} » impossible" to Core.lastError()
                }
            }
        }
    }

    fun connectClicked(m: Machine, wake: Boolean) {
        val t = typed
        when {
            m.saved != null -> connect(m, wake, null, true)
            t != null && t.first == m.id -> connect(m, wake, t.second, t.third)
            else -> asking = PasswordAsk(m, wake)
        }
    }

    // ---------- session en cours ----------
    session?.let { s ->
        RemoteScreen(s.handle, s.name, onClose = { lost ->
            Core.close(s.handle)
            session = null
            toast(if (lost) "La connexion a été perdue." else "Déconnecté.")
        })
        return
    }

    // État des ordinateurs (0 éteint, 1 allumé, 2 déjà contrôlé), sondés toutes les 5 s.
    var presence by remember { mutableStateOf<Map<String, Int>>(emptyMap()) }
    LaunchedEffect(machines) {
        while (true) {
            val list = machines
            presence = coroutineScope {
                list.map { m -> async(Dispatchers.IO) { m.target to Core.probe(m.target) } }.awaitAll().toMap()
            }
            delay(5000)
        }
    }
    val context = LocalContext.current
    val version = remember {
        runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull() ?: "?"
    }
    var update by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) { update = withContext(Dispatchers.IO) { newerRelease(version) } }

    Scaffold(
        containerColor = Bg,
        snackbarHost = { SnackbarHost(snackbar) },
        floatingActionButton = {
            ExtendedFloatingActionButton(
                onClick = { editing = Machine() },
                icon = { Icon(Icons.Filled.Add, null) },
                text = { Text("Ajouter") },
                containerColor = Accent,
                contentColor = Color.White,
            )
        },
    ) { pad ->
        LazyColumn(
            modifier = Modifier.fillMaxSize().padding(pad),
            contentPadding = PaddingValues(start = 20.dp, end = 20.dp, top = 24.dp, bottom = 96.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            item {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    AppBadge()
                    Spacer(Modifier.width(14.dp))
                    Column {
                        Text("Reemote", fontSize = 26.sp, fontWeight = FontWeight.Bold)
                        Text("Allumez et contrôlez vos ordinateurs", color = Muted, fontSize = 14.sp)
                    }
                }
                Spacer(Modifier.height(12.dp))
            }
            if (machines.isEmpty()) item { EmptyState() }
            items(machines, key = { it.id }) { m ->
                MachineCard(
                    m,
                    presence[m.target],
                    onConnect = { connectClicked(m, false) },
                    onWakeConnect = { connectClicked(m, true) },
                    onWake = {
                        scope.launch {
                            val err = withContext(Dispatchers.IO) { Core.wake(m.mac, m.address) }
                            toast(err ?: "Signal d'allumage envoyé à « ${m.name} ».")
                        }
                    },
                    onEdit = { editing = m },
                    onDelete = { deleting = m },
                )
            }
            item {
                Column(Modifier.fillMaxWidth().padding(top = 16.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Text("Reemote · version $version", color = Muted, fontSize = 12.sp, textAlign = TextAlign.Center)
                    update?.let { v ->
                        TextButton(onClick = {
                            context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(LATEST_APK)))
                        }) { Text("⬇ Mettre à jour vers la version $v") }
                    }
                }
            }
        }
    }

    editing?.let { m ->
        EditDialog(m, onDismiss = { editing = null }, onSave = { new ->
            val keepKey = machines.find { it.id == new.id }?.let { if (it.address == new.address && it.remoteId == new.remoteId) it.saved else null }
            val fixed = new.copy(saved = keepKey)
            update(if (machines.any { it.id == new.id }) machines.map { if (it.id == new.id) fixed else it } else machines + fixed)
            editing = null
        })
    }
    failure?.let { (title, message) ->
        AlertDialog(
            onDismissRequest = { failure = null },
            title = { Text(title) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(message, color = Danger)
                    Text(
                        "Vérifiez que l'accès à distance est activé sur l'ordinateur, que le téléphone est " +
                            "sur le même réseau Wi-Fi, et que le pare-feu autorise Reemote.",
                        color = Muted, fontSize = 14.sp,
                    )
                }
            },
            confirmButton = { TextButton(onClick = { failure = null }) { Text("OK") } },
        )
    }
    deleting?.let { m ->
        AlertDialog(
            onDismissRequest = { deleting = null },
            title = { Text("Supprimer « ${m.name} » ?") },
            confirmButton = {
                TextButton(onClick = { update(machines.filter { it.id != m.id }); if (typed?.first == m.id) typed = null; deleting = null }) {
                    Text("Supprimer", color = Danger)
                }
            },
            dismissButton = { TextButton(onClick = { deleting = null }) { Text("Annuler") } },
        )
    }
    asking?.let { a ->
        PasswordDialog(a, onDismiss = { asking = null }, onConnect = { pw, rem ->
            asking = null
            connect(a.machine, a.wake, pw, rem)
        })
    }
    connecting?.let { c ->
        var status by remember { mutableStateOf("Connexion…") }
        LaunchedEffect(c) {
            while (true) { status = Core.status().ifEmpty { "Connexion…" }; delay(300) }
        }
        AlertDialog(
            onDismissRequest = {},
            title = { Text("Connexion à « ${c.machine.name} »") },
            text = {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 3.dp)
                    Spacer(Modifier.width(16.dp))
                    Text(status)
                }
            },
            confirmButton = {},
            dismissButton = {
                TextButton(onClick = { Core.cancelConnect(); connecting = null }) { Text("Annuler") }
            },
        )
    }
}

@Composable
private fun AppBadge() {
    Box(
        Modifier.size(52.dp).clip(RoundedCornerShape(14.dp))
            .background(Brush.linearGradient(listOf(Accent, Color(0xFF7C4DFF)))),
        contentAlignment = Alignment.Center,
    ) { Text("⏻", fontSize = 26.sp, color = Color.White) }
}

@Composable
private fun EmptyState() {
    Card(colors = CardDefaults.cardColors(containerColor = CardColor), shape = RoundedCornerShape(18.dp)) {
        Column(Modifier.fillMaxWidth().padding(28.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Text("🖥", fontSize = 44.sp)
            Spacer(Modifier.height(8.dp))
            Text("Aucun ordinateur pour l'instant", fontWeight = FontWeight.SemiBold, fontSize = 17.sp)
            Spacer(Modifier.height(6.dp))
            Text(
                "Installez Reemote sur votre PC ou Mac, activez « Accès à distance » " +
                    "dans « Cet ordinateur », puis ajoutez-le ici avec son adresse IP.",
                color = Muted, fontSize = 14.sp,
            )
        }
    }
}

@Composable
private fun MachineCard(
    m: Machine,
    state: Int?,
    onConnect: () -> Unit,
    onWakeConnect: () -> Unit,
    onWake: () -> Unit,
    onEdit: () -> Unit,
    onDelete: () -> Unit,
) {
    var menu by remember { mutableStateOf(false) }
    Card(
        colors = CardDefaults.cardColors(containerColor = CardColor),
        shape = RoundedCornerShape(18.dp),
        modifier = Modifier.fillMaxWidth().border(1.dp, Border, RoundedCornerShape(18.dp)),
    ) {
        Column(Modifier.padding(18.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                PowerBadge(state)
                Spacer(Modifier.width(12.dp))
                Column(Modifier.weight(1f)) {
                    Text(m.name, fontWeight = FontWeight.SemiBold, fontSize = 18.sp)
                    val (color, label) = when (state) {
                        1 -> Success to "Allumé"
                        2 -> Warning to "Allumé · déjà contrôlé"
                        0 -> Muted to "Éteint ou injoignable"
                        else -> Muted to "Recherche…"
                    }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Box(Modifier.size(8.dp).clip(CircleShape).background(color))
                        Spacer(Modifier.width(6.dp))
                        Text(label, color = color, fontSize = 13.sp)
                    }
                    Text(if (m.address.isBlank()) "À distance" else m.address, color = Muted, fontSize = 14.sp)
                    if (m.saved != null) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Icon(Icons.Filled.Lock, null, tint = Muted, modifier = Modifier.size(12.dp))
                            Spacer(Modifier.width(4.dp))
                            Text("Mot de passe mémorisé", color = Muted, fontSize = 12.sp)
                        }
                    }
                }
                Box {
                    IconButton(onClick = { menu = true }) { Icon(Icons.Filled.MoreVert, "Options") }
                    DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                        DropdownMenuItem(text = { Text("Modifier") }, leadingIcon = { Icon(Icons.Filled.Edit, null) },
                            onClick = { menu = false; onEdit() })
                        DropdownMenuItem(text = { Text("Supprimer", color = Danger) },
                            leadingIcon = { Icon(Icons.Filled.Delete, null, tint = Danger) },
                            onClick = { menu = false; onDelete() })
                    }
                }
            }
            Spacer(Modifier.height(14.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = onConnect, modifier = Modifier.weight(1f), shape = RoundedCornerShape(12.dp)) {
                    Text("Se connecter")
                }
                if (m.hasMac) {
                    FilledTonalButton(onClick = onWakeConnect, modifier = Modifier.weight(1f), shape = RoundedCornerShape(12.dp)) {
                        Text("⚡ Allumer + connecter", maxLines = 1)
                    }
                }
            }
            if (m.hasMac) {
                TextButton(onClick = onWake) { Text("Allumer seulement") }
            }
        }
    }
}

@Composable
private fun EditDialog(m: Machine, onDismiss: () -> Unit, onSave: (Machine) -> Unit) {
    var name by remember { mutableStateOf(m.name) }
    var address by remember { mutableStateOf(m.address) }
    var mac by remember { mutableStateOf(m.mac) }
    var remoteId by remember { mutableStateOf(m.remoteId) }
    var error by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(if (m.name.isEmpty()) "Ajouter un ordinateur" else "Modifier l'ordinateur") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedTextField(name, { name = it }, label = { Text("Nom") }, placeholder = { Text("PC du bureau") }, singleLine = true)
                OutlinedTextField(address, { address = it }, label = { Text("Adresse IP (réseau local)") }, placeholder = { Text("192.168.1.42") },
                    singleLine = true, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri))
                OutlinedTextField(remoteId, { remoteId = it }, label = { Text("Identifiant à distance (facultatif)") },
                    placeholder = { Text("Collez l'identifiant affiché sur l'ordinateur") }, singleLine = true)
                OutlinedTextField(mac, { mac = it }, label = { Text("Adresse MAC (pour l'allumer)") },
                    placeholder = { Text("AA:BB:CC:DD:EE:FF") }, singleLine = true)
                Text("Ces informations s'affichent dans « Cet ordinateur » sur le PC ou Mac.", color = Muted, fontSize = 12.sp)
                if (error.isNotEmpty()) Text(error, color = Danger)
            }
        },
        confirmButton = {
            TextButton(onClick = {
                when {
                    name.isBlank() || (address.isBlank() && remoteId.isBlank()) -> error = "Le nom et l'adresse (ou l'identifiant à distance) sont obligatoires."
                    mac.isNotBlank() && !isValidMac(mac.trim()) -> error = "Adresse MAC invalide."
                    else -> onSave(m.copy(name = name.trim(), address = address.trim(), remoteId = remoteId.trim(), mac = mac.trim().uppercase()))
                }
            }) { Text("Enregistrer") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Annuler") } },
    )
}

@Composable
private fun PasswordDialog(a: PasswordAsk, onDismiss: () -> Unit, onConnect: (String, Boolean) -> Unit) {
    var pw by remember { mutableStateOf("") }
    var rem by remember { mutableStateOf(true) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Connexion à « ${a.machine.name} »") },
        text = {
            Column {
                OutlinedTextField(pw, { pw = it }, label = { Text("Mot de passe") }, singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Checkbox(rem, { rem = it })
                    Text("Se souvenir du mot de passe")
                }
                if (a.error.isNotEmpty()) Text(a.error, color = Danger)
            }
        },
        confirmButton = { TextButton(enabled = pw.isNotEmpty(), onClick = { onConnect(pw, rem) }) { Text("Se connecter") } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Annuler") } },
    )
}

// ---------- écran de session ----------

@Composable
private fun RemoteScreen(handle: Long, name: String, onClose: (lost: Boolean) -> Unit) {
    val hostView = LocalView.current
    val sticky = remember { StickyMods() }
    var mods by remember { mutableIntStateOf(0) }
    var keyboard by remember { mutableStateOf(false) }
    var remote by remember { mutableStateOf<RemoteView?>(null) }
    var showBars by remember { mutableStateOf(true) }
    var monitors by remember { mutableStateOf<List<String>>(emptyList()) }
    var activeMonitor by remember { mutableIntStateOf(0) }
    var monitorMenu by remember { mutableStateOf(false) }

    // Liste des écrans envoyée par l'ordinateur (relue deux fois par seconde).
    LaunchedEffect(handle) {
        while (true) {
            val parts = Core.monitors(handle)?.split("\n")
            if (parts != null && parts.size >= 2 && parts[0] != "0") {
                monitors = parts.drop(2)
                activeMonitor = parts[1].toIntOrNull() ?: 0
            }
            delay(500)
        }
    }

    BackHandler { onClose(false) }

    // Plein écran pendant la session.
    DisposableEffect(Unit) {
        val window = (hostView.context as ComponentActivity).window
        val ctl = WindowCompat.getInsetsController(window, hostView)
        ctl.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        ctl.hide(WindowInsetsCompat.Type.systemBars())
        onDispose { ctl.show(WindowInsetsCompat.Type.systemBars()) }
    }

    Box(Modifier.fillMaxSize().background(Color.Black).imePadding()) {
        AndroidView(
            modifier = Modifier.fillMaxSize(),
            factory = { ctx ->
                sticky.onChange = { mods = it }
                RemoteView(ctx, handle, sticky) { onClose(true) }.also { remote = it }
            },
        )
        Column(Modifier.fillMaxWidth().align(Alignment.TopCenter)) {
            Row(
                Modifier.fillMaxWidth().background(Panel.copy(alpha = 0.92f)).statusBarsPadding()
                    .padding(horizontal = 12.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(Modifier.size(9.dp).clip(CircleShape).background(Success))
                Spacer(Modifier.width(8.dp))
                Text(name, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f), maxLines = 1)
                if (monitors.size > 1) {
                    Box {
                        TextButton(onClick = { monitorMenu = true }) { Text("🖥 Écran ${activeMonitor + 1}") }
                        DropdownMenu(expanded = monitorMenu, onDismissRequest = { monitorMenu = false }) {
                            monitors.forEachIndexed { i, n ->
                                DropdownMenuItem(
                                    text = { Text(if (i == activeMonitor) "✓ $n" else n) },
                                    onClick = {
                                        monitorMenu = false
                                        activeMonitor = i
                                        Core.selectMonitor(handle, i)
                                    },
                                )
                            }
                        }
                    }
                }
                TextButton(onClick = { showBars = !showBars }) { Text(if (showBars) "Masquer" else "Touches") }
                TextButton(onClick = { keyboard = !keyboard; remote?.toggleKeyboard(keyboard) }) { Text("⌨ Clavier") }
                Button(
                    onClick = { onClose(false) },
                    colors = ButtonDefaults.buttonColors(containerColor = Danger),
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 4.dp),
                ) { Text("Quitter") }
            }
            if (showBars) {
                Row(
                    Modifier.fillMaxWidth().background(Panel.copy(alpha = 0.85f))
                        .horizontalScroll(rememberScrollState()).padding(horizontal = 6.dp, vertical = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    ModKey("Ctrl", Core.MOD_CTRL, mods, sticky)
                    ModKey("Alt", Core.MOD_ALT, mods, sticky)
                    ModKey("Maj", Core.MOD_SHIFT, mods, sticky)
                    SpecialKey("Échap", Core.ESCAPE, remote)
                    SpecialKey("Tab", Core.TAB, remote)
                    SpecialKey("←", Core.LEFT, remote)
                    SpecialKey("↑", Core.UP, remote)
                    SpecialKey("↓", Core.DOWN, remote)
                    SpecialKey("→", Core.RIGHT, remote)
                    SpecialKey("Suppr", Core.DELETE, remote)
                    SpecialKey("⏎", Core.ENTER, remote)
                }
            }
        }
    }
}

@Composable
private fun ModKey(label: String, bit: Int, mods: Int, sticky: StickyMods) {
    FilterChip(selected = mods and bit != 0, onClick = { sticky.toggle(bit) }, label = { Text(label, fontSize = 13.sp) })
}

@Composable
private fun SpecialKey(label: String, code: Int, remote: RemoteView?) {
    AssistChip(onClick = { remote?.special(code) }, label = { Text(label, fontSize = 13.sp) })
}

/** Icône de l'ordinateur : dégradé bleu s'il est allumé, orange s'il est déjà contrôlé, gris s'il est éteint. */
@Composable
private fun PowerBadge(state: Int?) {
    val bg = when (state) {
        1 -> Brush.linearGradient(listOf(Accent, Color(0xFF7C4DFF)))
        2 -> Brush.linearGradient(listOf(Warning, Color(0xFFFF7A45)))
        else -> Brush.linearGradient(listOf(Border, Border))
    }
    Box(Modifier.size(46.dp).clip(RoundedCornerShape(13.dp)).background(bg), contentAlignment = Alignment.Center) {
        Text("⏻", fontSize = 22.sp, color = if (state == 1 || state == 2) Color.White else Muted)
    }
}

private const val LATEST_APK = "https://github.com/NiTnEuQs/Reemote/releases/latest/download/Reemote.apk"

/** Numéro de la dernière release GitHub si elle est plus récente que [current], sinon null. */
private fun newerRelease(current: String): String? = runCatching {
    val c = URL("https://api.github.com/repos/NiTnEuQs/Reemote/releases/latest").openConnection() as HttpURLConnection
    c.connectTimeout = 10_000
    c.readTimeout = 10_000
    c.setRequestProperty("Accept", "application/vnd.github+json")
    val tag = c.inputStream.use { JSONObject(it.reader().readText()).getString("tag_name") }.trimStart('v', 'V')
    if (compareVersions(tag, current) > 0) tag else null
}.getOrNull()

private fun compareVersions(a: String, b: String): Int {
    fun parts(v: String) = v.trimStart('v', 'V').split('.', '-', '+').map { it.toIntOrNull() ?: 0 }.let { it + List(3) { 0 } }.take(3)
    val (x, y) = parts(a) to parts(b)
    for (i in 0 until 3) if (x[i] != y[i]) return x[i].compareTo(y[i])
    return 0
}
