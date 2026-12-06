<?php
	define('USE_DATABASE',1);
	include 'databank.php';
	include 'common.php';

	$fields = array('secret' => (string)getenv("XEN_HCAPTCHA_SECRET"), 'remoteip' => $_SERVER['REMOTE_ADDR']);
	// Rejects tokens that were issued for some other site.
	if (getenv("XEN_HCAPTCHA_SITEKEY")) {
		$fields['sitekey'] = getenv("XEN_HCAPTCHA_SITEKEY");
	}

	// The override exists for the tests; unset means hCaptcha.
	handle_submission($DB_OBJ, 'index.php', 'h-captcha-response',
		getenv("XEN_HCAPTCHA_VERIFY_URL") ?: "https://api.hcaptcha.com/siteverify", $fields);
?>
