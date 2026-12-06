<?php
	// Shared by the verification pages and their form handlers.

	// Everything a page can say about a submission. The URL only selects an entry.
	const STATUS_ERRORS = array(
		'no-token' => 'No captcha token received.',
		'failed' => 'Captcha validation failed.',
		'error' => 'Something went wrong on our side.',
	);

	// reCAPTCHA is an optional alternative, offered only when its keys are set.
	function recaptcha_configured() {
		return getenv("XEN_RECAPTCHA_SITEKEY") && getenv("XEN_RECAPTCHA_SECRET");
	}

	// A request value as text; missing values and arrays become ''.
	function request_text($source, $name) {
		return isset($source[$name]) && is_string($source[$name]) ? $source[$name] : '';
	}

	function h($text) {
		return htmlspecialchars((string)$text, ENT_QUOTES, 'UTF-8');
	}

	// The verify row for an activation ID, or null.
	function find_record($db, $actid) {
		$stmt = $db->prepare("SELECT verified FROM `verify` WHERE challenge=?");
		$stmt->bind_param("s", $actid);
		$stmt->execute();
		return $stmt->get_result()->fetch_assoc();
	}

	// What a page should show. 'final' means there is no form to offer.
	function page_state($db, $actid, $status) {
		if ($actid === '') {
			return array('final' => true, 'ok' => false, 'message' => 'No activation ID specified.');
		}
		try {
			$record = find_record($db, $actid);
		} catch (mysqli_sql_exception $e) {
			error_log('Verification lookup failed: ' . $e->getMessage());
			return array('final' => true, 'ok' => false, 'message' => STATUS_ERRORS['error']);
		}
		if ($record === null) {
			return array('final' => true, 'ok' => false, 'message' => 'The provided activation key is not valid.');
		}
		// Success is only ever reported from the database, never from the URL.
		if ($record['verified'] > 0) {
			$message = $status === 'ok' ? "Successfully verified that you're not an evil robot :)"
				: 'This key has already been activated.';
			return array('final' => true, 'ok' => true, 'message' => $message);
		}
		return array('final' => false, 'ok' => false, 'message' => STATUS_ERRORS[$status] ?? null);
	}

	// Asks a captcha service about a token. Anything but a clear yes is a no.
	function captcha_accepts($url, $fields) {
		$curl = curl_init($url);
		curl_setopt($curl, CURLOPT_POST, true);
		curl_setopt($curl, CURLOPT_POSTFIELDS, http_build_query($fields));
		curl_setopt($curl, CURLOPT_RETURNTRANSFER, true);
		curl_setopt($curl, CURLOPT_TIMEOUT, 15);
		$response = curl_exec($curl);
		if ($response === false) {
			error_log('Captcha service unreachable: ' . curl_error($curl));
			return false;
		}
		$verdict = json_decode($response);
		return is_object($verdict) && isset($verdict->success) && $verdict->success === true;
	}

	// The verify button starts disabled; the captcha widget enables it once it has a token
	// and disables it again if that token expires or fails. The server still checks the token.
	function captcha_button_script() {
		echo <<<'HTML'
<script>
function captchaPassed() { document.getElementById('verify-button').disabled = false; }
function captchaCleared() { document.getElementById('verify-button').disabled = true; }
</script>
HTML;
	}

	function go_to($page, $actid, $status) {
		header('Location: ./' . $page . '?' . http_build_query(array('actid' => $actid, 'status' => $status)));
		exit;
	}

	// Handles a submitted form, then sends the visitor back to the page it came from.
	function handle_submission($db, $page, $token_field, $url, $fields) {
		$actid = request_text($_POST, 'actid');
		$token = request_text($_POST, $token_field);
		if ($token === '') {
			go_to($page, $actid, 'no-token');
		}
		if (!captcha_accepts($url, $fields + array('response' => $token))) {
			go_to($page, $actid, 'failed');
		}
		try {
			$stmt = $db->prepare("UPDATE verify SET verified=1,tverified=? WHERE challenge=?");
			$now = time();
			$stmt->bind_param("is", $now, $actid);
			$stmt->execute();
		} catch (mysqli_sql_exception $e) {
			error_log('Verification update failed: ' . $e->getMessage());
			go_to($page, $actid, 'error');
		}
		// An unknown ID changes no row; the page then says the key is not valid.
		go_to($page, $actid, 'ok');
	}
?>
