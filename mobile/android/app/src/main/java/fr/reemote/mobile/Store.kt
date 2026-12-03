package fr.reemote.mobile

import android.content.Context
import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID

data class Machine(
    val id: String = UUID.randomUUID().toString(),
    val name: String = "",
    val address: String = "",
    val mac: String = "",
    /** Identifiant pour la connexion à distance (facultatif). */
    val remoteId: String = "",
    /** Sel + clé (48 octets) mémorisés après une connexion réussie. */
    val saved: ByteArray? = null,
) {
    val hasMac get() = mac.isNotBlank()

    /** Cible transmise au cœur Rust : « adresse » ou « adresse#identifiant » (réseau local d'abord, puis distant). */
    val target get() = if (remoteId.isBlank()) address else "${address.trim()}#${remoteId.trim()}"
}

/** Liste des ordinateurs, dans le stockage privé de l'app (inaccessible aux autres apps). */
class Store(context: Context) {
    private val prefs = context.getSharedPreferences("ordinateurs", Context.MODE_PRIVATE)

    fun load(): List<Machine> {
        val arr = JSONArray(prefs.getString("liste", "[]"))
        return (0 until arr.length()).map { i ->
            val o = arr.getJSONObject(i)
            Machine(
                id = o.optString("id", UUID.randomUUID().toString()),
                name = o.optString("name"),
                address = o.optString("address"),
                mac = o.optString("mac"),
                remoteId = o.optString("remoteId"),
                saved = o.optString("saved").takeIf { it.isNotEmpty() }?.let { Base64.decode(it, Base64.NO_WRAP) },
            )
        }
    }

    fun save(list: List<Machine>) {
        val arr = JSONArray()
        list.forEach { m ->
            arr.put(JSONObject().apply {
                put("id", m.id)
                put("name", m.name)
                put("address", m.address)
                put("mac", m.mac)
                put("remoteId", m.remoteId)
                put("saved", m.saved?.let { Base64.encodeToString(it, Base64.NO_WRAP) } ?: "")
            })
        }
        prefs.edit().putString("liste", arr.toString()).apply()
    }
}

fun isValidMac(s: String): Boolean {
    val hex = s.filter { it != ':' && it != '-' && it != '.' }
    return hex.length == 12 && hex.all { it.isDigit() || it.lowercaseChar() in 'a'..'f' }
}
