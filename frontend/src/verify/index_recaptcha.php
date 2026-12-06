<?php
	define('USE_DATABASE',1);
	include 'databank.php';
	include 'common.php';

	if (!recaptcha_configured()) {
		go_to('index.php', request_text($_GET, 'actid'), '');
	}

	$sitekey = getenv("XEN_RECAPTCHA_SITEKEY");
	$actid = request_text($_GET, 'actid');
	$state = page_state($DB_OBJ, $actid, request_text($_GET, 'status'));
?>
<html>
	<head>

		<link rel="stylesheet" type="text/css" href="/verify/xga.breathe.css">
		<link rel="stylesheet" type="text/css" href="/verify/xga.nav.css">
			<!-- Bootstrap core CSS -->


			<!-- Custom fonts for this template -->
		<script src="https://code.jquery.com/jquery-1.7.2.js"></script>
		<link href="https://fonts.googleapis.com/css?family=Catamaran:100,200,300,400,500,600,700,800,900" rel="stylesheet">
		<link href="https://fonts.googleapis.com/css?family=Lato:100,100i,300,300i,400,400i,700,700i,900,900i" rel="stylesheet">
		<script src='https://www.google.com/recaptcha/api.js'></script>
		<link rel="stylesheet" href="https://www.w3schools.com/w3css/4/w3.css">
		<link rel="stylesheet" href="https://fonts.googleapis.com/css?family=Raleway">
		<meta name="viewport" content="height=device-height initial-scale=1.0">
		<!-- Custom styles for this template -->




	</head>





	<body onload="">




		<center>
			  <div class="w3-display-middle w3-text-white">
			  <form action="/verify/verify_recaptcha.php" method="post">
					<img src="/verify/xayrga.png" class="w3-animate-top"  height="150" width="150">
					<h1 class="w3-animate-top">Xenforce</h1>
					<p class="w3-center">Xenforce protects your telegram groups against bots and other kinds of trouble.</p>
					<hr class="w3-border-grey" style="margin:auto;width:40%">
					<?php
						if ($state['final']) {
							$colour = $state['ok'] ? 'w3-green' : 'w3-red';
							echo('<p class="w3-center ' . $colour . '">' . h($state['message']) . '<br>');
							echo($state['ok'] ? 'You may now close this window.</p>' : '</p>');
							die();
						}
					?>


					<p class="w3-center">The group you've attempted to join is protected by XEnforce.</p>
					<p class="w3-center">You must complete the verification below, or you'll be removed from the group.</p>


					<p class="w3-large w3-center">Please verify that you're human.</p>
					<?php captcha_button_script(); ?>
					<div class="g-recaptcha" data-sitekey="<?php echo h($sitekey)?>" data-callback="captchaPassed" data-expired-callback="captchaCleared" data-error-callback="captchaCleared"></div>

					  <input type="submit" id="verify-button" class="w3-button w3-large w3-white" value="Verify me!" disabled>
					<input type="hidden" id="actid" name="actid" value="<?php echo h($actid)?>">
					<?php
						if ($state['message'] !== null) {
							echo('<p class="w3-center w3-red">An error occurred during validation:<br>' . h($state['message']) . '<br>Try again.</p>');
						}
					?>
				</form>
			  </div>
		</center>




	</body>


</html>
