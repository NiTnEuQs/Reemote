package fr.reemote.mobile

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.os.SystemClock
import android.text.InputType
import android.view.GestureDetector
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.ViewConfiguration
import android.view.View
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import java.nio.ByteBuffer
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min

/** Modificateurs « collants » activés depuis la barre de touches (Ctrl, Alt, Maj). */
class StickyMods {
    var mods = 0
    var onChange: (Int) -> Unit = {}
    fun toggle(m: Int) { mods = mods xor m; onChange(mods) }
    fun consume(): Int { val m = mods; if (m != 0) { mods = 0; onChange(0) }; return m }
}

/**
 * Affiche l'écran distant et le pilote comme un pavé tactile d'ordinateur portable :
 * - glisser un doigt : déplace le pointeur
 * - toucher : clic gauche ; toucher à deux doigts : clic droit
 * - appui long puis glisser : glisser-déposer
 * - glisser à deux doigts : défilement ; pincer : zoom (la vue suit le pointeur)
 */
@SuppressLint("ViewConstructor")
class RemoteView(
    context: Context,
    private val handle: Long,
    private val sticky: StickyMods,
    private val onLost: () -> Unit,
) : View(context) {

    private var bitmap: Bitmap? = null
    private var buffer: ByteBuffer? = null
    private var rw = 0
    private var rh = 0
    private var cursorX = 0f
    private var cursorY = 0f
    private var zoom = 1f
    private val drawMatrix = Matrix()
    private val bitmapPaint = Paint(Paint.FILTER_BITMAP_FLAG)
    private val cursorFill = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0xFFFFFFFF.toInt() }
    private val cursorStroke = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = 0xFF000000.toInt(); style = Paint.Style.STROKE; strokeWidth = 2f
    }
    private val density = resources.displayMetrics.density
    private var running = false
    private var lost = false

    // État des gestes
    private var lastX = 0f
    private var lastY = 0f
    private var two = false
    private var twoMode = 0 // 0 indécis, 1 défilement, 2 zoom
    private var twoStart = 0L
    private var startSpan = 0f
    private var lastSpan = 0f
    private var startFocusY = 0f
    private var lastFocusY = 0f
    private var scrollAcc = 0f
    private var dragging = false

    init {
        isFocusable = true
        isFocusableInTouchMode = true
        setBackgroundColor(0xFF000000.toInt())
    }

    private val poller = object : Runnable {
        override fun run() {
            pull()
            if (running) postDelayed(this, 33)
        }
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        running = true
        post(poller)
    }

    override fun onDetachedFromWindow() {
        running = false
        removeCallbacks(poller)
        super.onDetachedFromWindow()
    }

    private fun lose() {
        if (!lost) {
            lost = true
            running = false
            onLost()
        }
    }

    private fun pull() {
        val size = Core.frameSize(handle)
        if (size < 0) return lose()
        val w = (size ushr 32).toInt()
        val h = (size and 0xFFFFFFFFL).toInt()
        if (w <= 0 || h <= 0) return
        if (w != rw || h != rh || bitmap == null) {
            rw = w; rh = h
            bitmap?.recycle()
            bitmap = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
            buffer = ByteBuffer.allocateDirect(w * h * 4)
            cursorX = w / 2f; cursorY = h / 2f
        }
        val buf = buffer ?: return
        buf.rewind()
        when (Core.copyFrame(handle, buf)) {
            1 -> {
                buf.rewind()
                bitmap?.copyPixelsFromBuffer(buf)
                invalidate()
            }
            -1 -> lose()
        }
    }

    // ---------- affichage ----------

    private fun baseScale() = if (rw == 0) 1f else min(width / rw.toFloat(), height / rh.toFloat())
    private fun scale() = baseScale() * zoom

    private fun offsets(): Pair<Float, Float> {
        val s = scale()
        val iw = rw * s
        val ih = rh * s
        // Image plus petite que la vue : centrée. Sinon : la vue suit le pointeur.
        val tx = if (iw <= width) (width - iw) / 2 else (width / 2f - cursorX * s).coerceIn(width - iw, 0f)
        val ty = if (ih <= height) (height - ih) / 2 else (height / 2f - cursorY * s).coerceIn(height - ih, 0f)
        return tx to ty
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val bmp = bitmap ?: return
        val s = scale()
        val (tx, ty) = offsets()
        drawMatrix.reset()
        drawMatrix.setScale(s, s)
        drawMatrix.postTranslate(tx, ty)
        canvas.drawBitmap(bmp, drawMatrix, bitmapPaint)

        // Pointeur (la capture d'écran distante ne contient pas le curseur).
        val cx = tx + cursorX * s
        val cy = ty + cursorY * s
        val u = 1.1f * density
        val p = Path().apply {
            moveTo(cx, cy)
            lineTo(cx, cy + 17 * u)
            lineTo(cx + 4.5f * u, cy + 13 * u)
            lineTo(cx + 8 * u, cy + 20 * u)
            lineTo(cx + 10.5f * u, cy + 19 * u)
            lineTo(cx + 7 * u, cy + 12 * u)
            lineTo(cx + 12 * u, cy + 12 * u)
            close()
        }
        canvas.drawPath(p, cursorFill)
        canvas.drawPath(p, cursorStroke)
    }

    // ---------- souris ----------

    private fun moveCursorBy(dx: Float, dy: Float) {
        if (rw == 0) return
        val speed = 1.6f / scale()
        cursorX = (cursorX + dx * speed).coerceIn(0f, rw - 1f)
        cursorY = (cursorY + dy * speed).coerceIn(0f, rh - 1f)
        Core.mouseMove(handle, cursorX.toInt(), cursorY.toInt())
        invalidate()
    }

    private val gestures = GestureDetector(context, object : GestureDetector.SimpleOnGestureListener() {
        override fun onDown(e: MotionEvent) = true

        override fun onSingleTapUp(e: MotionEvent): Boolean {
            if (!two && !dragging) {
                Core.mouseMove(handle, cursorX.toInt(), cursorY.toInt())
                Core.click(handle, 0)
            }
            return true
        }

        // Le 2e appui d'un double-tap n'appelle plus onSingleTapUp : sans ceci, il était perdu.
        override fun onDoubleTapEvent(e: MotionEvent): Boolean {
            if (e.actionMasked == MotionEvent.ACTION_UP && !two && !dragging) {
                Core.click(handle, 0)
            }
            return true
        }

        override fun onLongPress(e: MotionEvent) {
            if (!two) {
                dragging = true
                Core.mouseButton(handle, 0, true)
                performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
            }
        }
    })

    private var moved = false
    private var downX = 0f
    private var downY = 0f
    private val touchSlop = ViewConfiguration.get(context).scaledTouchSlop

    private fun span(e: MotionEvent) = hypot(e.getX(0) - e.getX(1), e.getY(0) - e.getY(1))
    private fun focusY(e: MotionEvent) = (e.getY(0) + e.getY(1)) / 2

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(e: MotionEvent): Boolean {
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                two = false
                dragging = false
                moved = false
                downX = e.x; downY = e.y
                lastX = e.x; lastY = e.y
            }
            MotionEvent.ACTION_POINTER_DOWN -> if (e.pointerCount == 2) {
                two = true
                twoMode = 0
                twoStart = SystemClock.uptimeMillis()
                startSpan = span(e); lastSpan = startSpan
                startFocusY = focusY(e); lastFocusY = startFocusY
                scrollAcc = 0f
            }
            MotionEvent.ACTION_MOVE -> {
                if (two && e.pointerCount >= 2) {
                    val sp = span(e)
                    val fy = focusY(e)
                    if (twoMode == 0) {
                        if (abs(sp - startSpan) > 40 * density) twoMode = 2
                        else if (abs(fy - startFocusY) > 16 * density) twoMode = 1
                    }
                    if (twoMode == 2 && lastSpan > 0) {
                        zoom = (zoom * sp / lastSpan).coerceIn(1f, 5f)
                        invalidate()
                    }
                    if (twoMode == 1) {
                        // Doigts vers le haut = contenu vers le bas (comme sur un téléphone).
                        scrollAcc += lastFocusY - fy
                        val step = 28 * density
                        while (abs(scrollAcc) >= step) {
                            val dir = if (scrollAcc > 0) 1 else -1
                            Core.scroll(handle, dir)
                            scrollAcc -= dir * step
                        }
                    }
                    lastSpan = sp
                    lastFocusY = fy
                } else if (!two && e.pointerCount == 1) {
                    if (!moved && hypot(e.x - downX, e.y - downY) < touchSlop) return gestures.onTouchEvent(e).let { true }
                    moved = true
                    moveCursorBy(e.x - lastX, e.y - lastY)
                    lastX = e.x; lastY = e.y
                }
            }
            MotionEvent.ACTION_POINTER_UP -> if (two && e.pointerCount == 2) {
                if (twoMode == 0 && SystemClock.uptimeMillis() - twoStart < 300) Core.click(handle, 1)
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> if (dragging) {
                Core.mouseButton(handle, 0, false)
                dragging = false
            }
        }
        gestures.onTouchEvent(e)
        return true
    }

    // ---------- clavier ----------

    fun toggleKeyboard(show: Boolean) {
        val imm = context.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
        if (show) {
            requestFocus()
            imm.showSoftInput(this, InputMethodManager.SHOW_IMPLICIT)
        } else {
            imm.hideSoftInputFromWindow(windowToken, 0)
        }
    }

    /** Touche spéciale depuis la barre (Échap, flèches…), avec les modificateurs collants. */
    fun special(code: Int) {
        Core.key(handle, sticky.consume(), code, 0)
    }

    fun typeText(t: String) {
        val sb = StringBuilder()
        fun flush() { if (sb.isNotEmpty()) { Core.text(handle, sb.toString()); sb.clear() } }
        for (c in t) {
            when {
                c == '\n' -> { flush(); special(Core.ENTER) }
                sticky.mods != 0 -> { flush(); Core.key(handle, sticky.consume(), 0, c.code) }
                else -> sb.append(c)
            }
        }
        flush()
    }

    private fun keyCode(code: Int, event: KeyEvent?): Boolean {
        val sp = when (code) {
            KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER -> Core.ENTER
            KeyEvent.KEYCODE_DEL -> Core.BACKSPACE
            KeyEvent.KEYCODE_FORWARD_DEL -> Core.DELETE
            KeyEvent.KEYCODE_TAB -> Core.TAB
            KeyEvent.KEYCODE_ESCAPE -> Core.ESCAPE
            KeyEvent.KEYCODE_DPAD_LEFT -> Core.LEFT
            KeyEvent.KEYCODE_DPAD_RIGHT -> Core.RIGHT
            KeyEvent.KEYCODE_DPAD_UP -> Core.UP
            KeyEvent.KEYCODE_DPAD_DOWN -> Core.DOWN
            KeyEvent.KEYCODE_MOVE_HOME -> Core.HOME
            KeyEvent.KEYCODE_MOVE_END -> Core.END
            KeyEvent.KEYCODE_PAGE_UP -> Core.PAGE_UP
            KeyEvent.KEYCODE_PAGE_DOWN -> Core.PAGE_DOWN
            in KeyEvent.KEYCODE_F1..KeyEvent.KEYCODE_F12 -> Core.f(code - KeyEvent.KEYCODE_F1 + 1)
            else -> 0
        }
        if (sp != 0) {
            special(sp)
            return true
        }
        // Clavier physique : caractère imprimable.
        val uc = event?.unicodeChar ?: 0
        if (uc > 0) {
            typeText(String(Character.toChars(uc)))
            return true
        }
        return false
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        if (keyCode == KeyEvent.KEYCODE_BACK) return super.onKeyDown(keyCode, event)
        return keyCode(keyCode, event) || super.onKeyDown(keyCode, event)
    }

    override fun onCheckIsTextEditor() = true

    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection {
        // « Mot de passe visible » : désactive suggestions et saisie prédictive,
        // pour que chaque caractère soit envoyé immédiatement.
        outAttrs.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
        outAttrs.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_FULLSCREEN
        return object : BaseInputConnection(this, false) {
            override fun commitText(text: CharSequence?, newCursorPosition: Int): Boolean {
                text?.let { typeText(it.toString()) }
                return true
            }

            override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean {
                repeat(max(beforeLength, 1)) { special(Core.BACKSPACE) }
                return true
            }

            override fun sendKeyEvent(event: KeyEvent): Boolean {
                if (event.action == KeyEvent.ACTION_DOWN) keyCode(event.keyCode, event)
                return true
            }
        }
    }
}
